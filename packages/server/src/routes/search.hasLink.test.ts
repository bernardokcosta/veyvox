import Database from 'better-sqlite3';
import { drizzle } from 'drizzle-orm/better-sqlite3';
import Fastify, { type FastifyInstance } from 'fastify';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import * as schema from '../db/schema.js';
import { DEFAULT_EVERYONE_PERMISSIONS, permissionsToString } from '@veyvox/shared/src/permissions.js';
import { buildNativeDatabase, seedNativeUser } from '../testing/standaloneUpgrade.js';
import { searchRoutes } from './search.js';

let sqlite: Database.Database;
let db: ReturnType<typeof drizzle<typeof schema>>;
let app: FastifyInstance;
vi.mock('../db/index.js', () => ({ getDb: () => db, getRawDb: () => sqlite, schema }));
vi.mock('../utils/auth.js', () => ({ authenticate: async (req: { userId?: string }) => { req.userId = 'owner'; } }));
vi.mock('../ws/handler.js', () => ({ connectionManager: {} }));

const CONTENTS = {
  plain: 'no address here',
  word: 'we talked about http today',
  secure: 'look: https://example.test/a',
  insecure: 'old http://example.test/b',
  sticker: 'sticker:https://chat.example.test/api/stickers/assets/abc.webp',
};

beforeEach(async () => {
  sqlite = new Database(':memory:'); buildNativeDatabase(sqlite); db = drizzle(sqlite, { schema });
  seedNativeUser(sqlite, 'owner'); seedNativeUser(sqlite, 'friend');
  db.insert(schema.spaces).values({ id: 'space', name: 'space', ownerId: 'owner', createdAt: 1 }).run();
  db.insert(schema.spaceMembers).values({ spaceId: 'space', userId: 'owner', joinedAt: 1 }).run();
  db.insert(schema.roles).values({ id: 'space', spaceId: 'space', name: '@everyone', permissions: permissionsToString(DEFAULT_EVERYONE_PERMISSIONS), position: 0, createdAt: 1 }).run();
  db.insert(schema.channels).values({ id: 'chat', spaceId: 'space', name: 'chat', type: 'text', createdAt: 1 }).run();
  db.insert(schema.dmChannels).values({ id: 'dm', createdAt: 1 }).run();
  for (const userId of ['owner', 'friend']) db.insert(schema.dmMembers).values({ dmChannelId: 'dm', userId }).run();
  Object.entries(CONTENTS).forEach(([id, content], i) => {
    db.insert(schema.messages).values({ id, channelId: 'chat', userId: 'owner', content, createdAt: i + 1 }).run();
    db.insert(schema.dmMessages).values({ id, dmChannelId: 'dm', userId: 'owner', content, createdAt: i + 1 }).run();
  });
  app = Fastify(); await app.register(searchRoutes);
});
afterEach(async () => { await app.close(); sqlite.close(); });

describe.each([['channel', '/api/channels/chat/search'], ['DM', '/api/dm/dm/search']])('has=link in a %s search', (_name, url) => {
  const search = async (query: string) => {
    const body = (await app.inject(`${url}?${query}`)).json() as { results: { id: string }[]; totalCount: number };
    return { ids: body.results.map(m => m.id), totalCount: body.totalCount };
  };

  it('returns only messages with a web address, newest first, and counts them', async () => {
    expect(await search('has=link')).toEqual({ ids: ['insecure', 'secure'], totalCount: 2 });
  });

  it('combines with the text and pages', async () => {
    expect(await search('has=link&q=look')).toEqual({ ids: ['secure'], totalCount: 1 });
    expect(await search('has=link&limit=1&offset=1')).toEqual({ ids: ['secure'], totalCount: 2 });
  });
});
