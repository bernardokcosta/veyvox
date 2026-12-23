import { afterAll, beforeAll, describe, expect, it, vi } from 'vitest';
import Fastify, { type FastifyInstance } from 'fastify';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { DEFAULT_EVERYONE_PERMISSIONS, permissionsToString } from '@veyvox/shared/src/permissions.js';

/**
 * SQLITE_FULL through the real database and message route. `max_page_count`
 * makes SQLite fail exactly as it does when the disk has no room to grow.
 */
let root: string, app: FastifyInstance, token: string;
let database: typeof import('./index.js');
let handler: typeof import('../ws/handler.js');

const post = (content: string) => app.inject({
  method: 'POST', url: '/api/channels/channel/messages', headers: { authorization: `Bearer ${token}` }, payload: { content },
});
const history = async (): Promise<string[]> => {
  const response = await app.inject({ method: 'GET', url: '/api/channels/channel/messages', headers: { authorization: `Bearer ${token}` } });
  expect(response.statusCode).toBe(200);
  return (response.json() as Array<{ content: string }>).map(message => message.content.slice(0, 5));
};

beforeAll(async () => {
  root = fs.mkdtempSync(path.join(os.tmpdir(), 'veyvox-full-'));
  // config.ts reads the environment when it is first imported.
  vi.stubEnv('DB_PATH', path.join(root, 'backspace.db'));
  vi.stubEnv('UPLOAD_DIR', path.join(root, 'uploads'));
  vi.resetModules();
  database = await import('./index.js');
  handler = await import('../ws/handler.js');
  const { signJwt } = await import('../utils/auth.js');
  const { messageRoutes } = await import('../routes/messages.js');
  const { schema } = database;
  const db = database.getDb();
  const createdAt = Date.now();
  db.insert(schema.users).values({ id: 'user', username: 'user', passwordHash: 'x', createdAt }).run();
  db.insert(schema.spaces).values({ id: 'space', name: 'space', ownerId: 'user', createdAt }).run();
  db.insert(schema.roles).values({ id: 'space', spaceId: 'space', name: '@everyone', permissions: permissionsToString(DEFAULT_EVERYONE_PERMISSIONS), createdAt }).run();
  db.insert(schema.spaceMembers).values({ spaceId: 'space', userId: 'user', joinedAt: createdAt }).run();
  db.insert(schema.channels).values({ id: 'channel', spaceId: 'space', name: 'channel', type: 'text', createdAt }).run();
  token = signJwt({ userId: 'user', username: 'user' });
  app = Fastify({ logger: false });
  await app.register(messageRoutes);
  await app.ready();
}, 60_000);

afterAll(async () => {
  await app?.close();
  database?.closeDatabase();
  vi.unstubAllEnvs();
  fs.rmSync(root, { recursive: true, force: true });
});

describe('a full disk', () => {
  it('refuses the write without announcing it, keeps serving reads, and recovers once there is room', async () => {
    const raw = database.getRawDb();
    const broadcast = vi.spyOn(handler.connectionManager, 'sendToChannel');
    expect((await post('first')).statusCode).toBe(201);
    expect(broadcast).toHaveBeenCalledOnce();

    // The migrations leave free pages behind, which would absorb the writes below.
    raw.exec('VACUUM');
    const pages = raw.pragma('page_count', { simple: true }) as number;
    raw.pragma(`max_page_count = ${pages}`);
    // Nearly a page each: what is left inside the existing pages runs out at once.
    let refused = await post(`large${'x'.repeat(3900)}`);
    for (let n = 0; n < 8 && refused.statusCode === 201; n++) refused = await post(`large${'x'.repeat(3900)}`);
    expect(refused.statusCode).toBe(500);
    expect(refused.json()).toMatchObject({ code: 'SQLITE_FULL' });
    const stored = (raw.prepare('SELECT COUNT(*) AS n FROM messages').get() as { n: number }).n;
    expect(broadcast).toHaveBeenCalledTimes(stored);
    expect(await history()).toHaveLength(stored);
    expect(await history()).toContain('first');

    raw.pragma('max_page_count = 1073741823');
    expect((await post('after')).statusCode).toBe(201);
    expect(await history()).toHaveLength(stored + 1);
    expect(raw.pragma('integrity_check', { simple: true })).toBe('ok');
  }, 30_000);
});
