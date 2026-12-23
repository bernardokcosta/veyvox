import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import Fastify, { type FastifyInstance } from 'fastify';
import Database from 'better-sqlite3';
import { drizzle } from 'drizzle-orm/better-sqlite3';
import { SIDEBAR_DM_LIMIT } from '@veyvox/shared';
import * as schema from '../db/schema.js';
import { buildNativeDatabase, seedNativeUser } from '../testing/standaloneUpgrade.js';
import { signJwt } from '../utils/auth.js';
import { readSidebarDms } from '../utils/sidebarDms.js';

let sqlite: Database.Database;
let db: ReturnType<typeof drizzle<typeof schema>>;
let app: FastifyInstance;
const sendToUser = vi.fn();
vi.mock('../db/index.js', () => ({ getDb: () => db, getRawDb: () => sqlite, schema }));
vi.mock('../ws/handler.js', () => ({ connectionManager: { sendToUser: (...args: unknown[]) => sendToUser(...args) } }));

beforeEach(async () => {
  sqlite = new Database(':memory:');
  buildNativeDatabase(sqlite);
  db = drizzle(sqlite, { schema });
  seedNativeUser(sqlite, 'native');
  seedNativeUser(sqlite, 'other');
  sqlite.exec(`INSERT INTO dm_channels (id,created_at) VALUES ('a',1),('b',1),('foreign',1);
    INSERT INTO dm_members (dm_channel_id,user_id) VALUES ('a','native'),('b','native'),('foreign','other');`);
  sendToUser.mockReset();
  app = Fastify();
  const { userRoutes } = await import('./users.js');
  await app.register(userRoutes);
});
afterEach(async () => { await app.close(); sqlite.close(); });

const put = (dmChannelIds: unknown) => app.inject({
  method: 'PUT', url: '/api/users/@me/sidebar-dms', payload: { dmChannelIds },
  headers: { authorization: `Bearer ${signJwt({ userId: 'native', username: 'native' })}` },
});

describe('PUT /api/users/@me/sidebar-dms', () => {
  it('replaces the list in order and tells every device', async () => {
    await put(['a']);
    const response = await put(['b', 'a', 'b']);
    expect(response.json()).toEqual({ dmChannelIds: ['b', 'a'] });
    expect(sendToUser).toHaveBeenLastCalledWith('native', { type: 'sidebar_dms_updated', dmChannelIds: ['b', 'a'] });
  });

  it('keeps out a conversation the user is not in, and one they left', async () => {
    expect((await put(['foreign', 'nowhere', 'a'])).json()).toEqual({ dmChannelIds: ['a'] });
    sqlite.exec("DELETE FROM dm_members WHERE dm_channel_id = 'a'");
    expect(readSidebarDms('native')).toEqual([]);
  });

  it('refuses what is not a list of ids', async () => {
    for (const body of ['a', [1], Array.from({ length: SIDEBAR_DM_LIMIT + 1 }, (_, i) => String(i))]) {
      expect((await put(body)).statusCode).toBe(400);
    }
    expect(sendToUser).not.toHaveBeenCalled();
  });
});
