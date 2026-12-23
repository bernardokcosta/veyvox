import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import Fastify, { type FastifyInstance } from 'fastify';
import Database from 'better-sqlite3';
import { drizzle } from 'drizzle-orm/better-sqlite3';
import { eq } from 'drizzle-orm';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import * as schema from '../db/schema.js';
import { setWorkerId } from '../utils/snowflake.js';
import { DEFAULT_EVERYONE_PERMISSIONS, PermissionBits, permissionsToString } from '@veyvox/shared/src/permissions.js';

/** A send repeated with its `clientId`: one message, one broadcast, the stored message as the answer. */

setWorkerId(5);

let sqlite: Database.Database;
let testDb: ReturnType<typeof drizzle<typeof schema>>;
let currentUserId = 'ann';

vi.mock('../db/index.js', () => ({ getDb: () => testDb, getRawDb: () => sqlite, schema }));
vi.mock('../utils/auth.js', () => ({
  authenticate: async (req: { userId?: string }) => { req.userId = currentUserId; },
}));
vi.mock('../ws/handler.js', () => ({
  connectionManager: {
    sendToUser: vi.fn(), sendToChannel: vi.fn(), sendToSpace: vi.fn(), sendToDmMembers: vi.fn(), sendToRoom: vi.fn(), sendToAdmins: vi.fn(),
    getUserRoom: () => undefined, getRoom: () => undefined, getAllRooms: () => new Map(), getAllOnlineUserIds: () => [],
  },
}));
vi.mock('../utils/embedResolver.js', async (importActual) => ({
  ...await importActual<typeof import('../utils/embedResolver.js')>(),
  resolveEmbeds: vi.fn(async () => {}),
}));

import { connectionManager } from '../ws/handler.js';
import { resolveEmbeds } from '../utils/embedResolver.js';
import { pruneSendKeys, SEND_KEY_RETENTION_MS } from '../utils/messageSendKeys.js';

const NOW = 1_700_000_000_000;
const KEY = '0f3e8a52-1111-4222-8333-444455556666';
const drizzleDir = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '../../drizzle');
let app: FastifyInstance;

beforeEach(async () => {
  sqlite = new Database(':memory:');
  sqlite.pragma('foreign_keys = ON');
  for (const file of fs.readdirSync(drizzleDir).filter(name => name.endsWith('.sql')).sort()) {
    for (const statement of fs.readFileSync(path.join(drizzleDir, file), 'utf8').split(/-->\s*statement-breakpoint/)) {
      if (statement.trim()) sqlite.exec(statement);
    }
  }
  testDb = drizzle(sqlite, { schema });
  for (const id of ['owner', 'ann', 'bob']) testDb.insert(schema.users).values({ id, username: id, passwordHash: 'x', createdAt: NOW }).run();
  testDb.insert(schema.spaces).values({ id: 'space', name: 'space', ownerId: 'owner', inviteCode: 'code', visibility: 'private', createdAt: NOW }).run();
  testDb.insert(schema.roles).values({ id: 'space', spaceId: 'space', name: '@everyone', permissions: permissionsToString(DEFAULT_EVERYONE_PERMISSIONS), createdAt: NOW }).run();
  for (const userId of ['ann', 'bob']) testDb.insert(schema.spaceMembers).values({ spaceId: 'space', userId, joinedAt: NOW }).run();
  for (const id of ['chan', 'other']) testDb.insert(schema.channels).values({ id, spaceId: 'space', name: id, type: 'text', position: 0, createdAt: NOW }).run();
  for (const id of ['dm', 'dm-other']) {
    testDb.insert(schema.dmChannels).values({ id, ownerId: null, createdAt: NOW, metadataUpdatedAt: 0 }).run();
    for (const userId of ['ann', 'bob']) testDb.insert(schema.dmMembers).values({ dmChannelId: id, userId, closed: 0 }).run();
  }
  currentUserId = 'ann';
  vi.clearAllMocks();
  app = Fastify({ logger: false });
  await app.register((await import('./messages.js')).messageRoutes);
  await app.register((await import('./dm.js')).dmRoutes);
  await app.ready();
});

afterEach(async () => {
  // The embed lookup of a test's last send runs after the answer.
  await new Promise(resolve => setImmediate(resolve));
  await app.close();
  sqlite.close();
});

const kinds = {
  channel: {
    url: '/api/channels/chan/messages', otherUrl: '/api/channels/other/messages', deleteUrl: (id: string) => `/api/messages/${id}`,
    rows: () => testDb.select().from(schema.messages).all(),
    broadcasts: () => vi.mocked(connectionManager.sendToChannel).mock.calls.filter(call => call[2].type === 'message_created').length,
  },
  dm: {
    url: '/api/dm/dm/messages', otherUrl: '/api/dm/dm-other/messages', deleteUrl: (id: string) => `/api/dm/messages/${id}`,
    rows: () => testDb.select().from(schema.dmMessages).all(),
    broadcasts: () => vi.mocked(connectionManager.sendToDmMembers).mock.calls.filter(call => call[1].type === 'dm_message_created').length
      || vi.mocked(connectionManager.sendToUser).mock.calls.filter(call => call[0] === 'bob' && call[1].type === 'dm_message_created').length,
  },
} as const;

async function post(url: string, payload: Record<string, unknown>): Promise<{ status: number; body: { id: string; content: string | null; code?: string; attachments: { id: string }[] } }> {
  const res = await app.inject({ method: 'POST', url, payload });
  return { status: res.statusCode, body: res.json() };
}

describe.each(['channel', 'dm'] as const)('a repeated %s send', (name) => {
  const kind = kinds[name];

  it('answers with the stored message, attachments included, and stores and broadcasts nothing again', async () => {
    testDb.insert(schema.attachments).values({ id: 'att', uploaderId: 'ann', filename: 'a.png', originalName: 'a.png', mimetype: 'image/png', size: 1, createdAt: NOW }).run();
    const payload = { content: 'once', attachments: ['att'], clientId: KEY };

    const first = await post(kind.url, payload);
    await new Promise(resolve => setImmediate(resolve));
    const again = await post(kind.url, payload);
    await new Promise(resolve => setImmediate(resolve));

    expect(first.status).toBe(201);
    expect(again.status).toBe(200);
    expect(again.body).toMatchObject({ id: first.body.id, content: 'once', attachments: [{ id: 'att' }] });
    expect(kind.rows()).toHaveLength(1);
    expect(kind.broadcasts()).toBe(1);
    expect(resolveEmbeds).toHaveBeenCalledTimes(1);
  });

  it('never brings back a message deleted since', async () => {
    const first = await post(kind.url, { content: 'gone', clientId: KEY });
    expect((await app.inject({ method: 'DELETE', url: kind.deleteUrl(first.body.id) })).statusCode).toBe(200);

    expect(await post(kind.url, { content: 'gone', clientId: KEY })).toMatchObject({ status: 404, body: { code: 'message_not_found' } });
    expect(kind.rows()).toEqual([]);
  });

  it('keeps the key to its user and its channel, and refuses a malformed one', async () => {
    await post(kind.url, { content: 'mine', clientId: KEY });
    expect(await post(kind.otherUrl, { content: 'mine', clientId: KEY })).toMatchObject({ status: 400, body: { code: 'validation_failed' } });
    for (const clientId of ['short', 'has space in it', 'x'.repeat(65), 12345678]) {
      expect((await post(kind.url, { content: 'mine', clientId })).status).toBe(400);
    }
    currentUserId = 'bob';
    expect((await post(kind.url, { content: 'mine', clientId: KEY })).status).toBe(201);
    expect(kind.rows()).toHaveLength(2);
  });

  it('stores a new message each time when the client sends no key', async () => {
    expect((await post(kind.url, { content: 'same' })).status).toBe(201);
    expect((await post(kind.url, { content: 'same' })).status).toBe(201);
    expect(kind.rows()).toHaveLength(2);
    expect(testDb.select().from(schema.messageSendKeys).all()).toEqual([]);
  });
});

it('answers a repeat with the refusal once the sender may no longer post', async () => {
  await post(kinds.channel.url, { content: 'hi', clientId: KEY });
  await post(kinds.dm.url, { content: 'hi', clientId: `${KEY}-dm` });
  testDb.insert(schema.channelOverrides).values({ channelId: 'chan', targetType: 'role', targetId: 'space', allow: '0', deny: permissionsToString(PermissionBits.SEND_MESSAGES) }).run();
  testDb.delete(schema.dmMembers).where(eq(schema.dmMembers.userId, 'ann')).run();

  expect((await post(kinds.channel.url, { content: 'hi', clientId: KEY })).status).toBe(403);
  expect(await post(kinds.dm.url, { content: 'hi', clientId: `${KEY}-dm` })).toMatchObject({ status: 403, body: { code: 'not_dm_member' } });
});

it('drops keys past their retention and keeps the others', () => {
  const key = (clientId: string, createdAt: number) => ({ userId: 'ann', clientId, channelId: 'chan', messageId: '1', createdAt });
  testDb.insert(schema.messageSendKeys).values([key('old-key-1', NOW - SEND_KEY_RETENTION_MS - 1), key('new-key-1', NOW - SEND_KEY_RETENTION_MS)]).run();
  expect(pruneSendKeys(NOW)).toBe(1);
  expect(testDb.select().from(schema.messageSendKeys).all().map(row => row.clientId)).toEqual(['new-key-1']);
});
