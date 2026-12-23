import Database from 'better-sqlite3';
import { drizzle } from 'drizzle-orm/better-sqlite3';
import { and, eq } from 'drizzle-orm';
import Fastify, { type FastifyInstance } from 'fastify';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import * as schema from '../db/schema.js';
import { MAX_PINS_PER_CHANNEL } from '@veyvox/shared';
import { PermissionBits } from '../utils/permissions.js';
import { DEFAULT_EVERYONE_PERMISSIONS, permissionsToString } from '@veyvox/shared/src/permissions.js';
import { searchRoutes } from './search.js';
import { setWorkerId } from '../utils/snowflake.js';
import { _resetActionLimits, PIN_LIMIT } from '../utils/rateLimits.js';
import { countChannelUnread, countDmUnread } from '../ws/channelUnreadCounts.js';
import { loadOpenDmChannels } from '../utils/dmChannelWire.js';
import { tombstoneUser } from '../utils/userDeletion.js';

setWorkerId(1);
let sqlite: Database.Database;
let testDb: ReturnType<typeof drizzle<typeof schema>>;
let app: FastifyInstance;
let currentUserId = 'owner';
const sendToChannel = vi.fn(), sendToDmMembers = vi.fn(), sendToUser = vi.fn();
vi.mock('../db/index.js', () => ({ getDb: () => testDb, getRawDb: () => sqlite, schema }));
vi.mock('../utils/auth.js', () => ({ authenticate: async (req: { userId?: string }) => { req.userId = currentUserId; } }));
vi.mock('../ws/handler.js', () => ({ connectionManager: {
  sendToChannel: (...args: unknown[]) => sendToChannel(...args),
  sendToDmMembers: (...args: unknown[]) => sendToDmMembers(...args),
  sendToUser: (...args: unknown[]) => sendToUser(...args),
} }));

beforeEach(async () => {
  sqlite = new Database(':memory:');
  sqlite.pragma('foreign_keys = ON');
  const { migrate } = await import('drizzle-orm/better-sqlite3/migrator');
  const path = await import('node:path');
  const { fileURLToPath } = await import('node:url');
  migrate(drizzle(sqlite), { migrationsFolder: path.resolve(path.dirname(fileURLToPath(import.meta.url)), '../../drizzle') });
  testDb = drizzle(sqlite, { schema });
  currentUserId = 'owner';
  sendToChannel.mockClear(); sendToDmMembers.mockClear(); sendToUser.mockClear();
  _resetActionLimits();
  for (const id of ['owner', 'manager', 'member']) {
    testDb.insert(schema.users).values({ id, username: id, passwordHash: 'x', createdAt: 1 }).run();
  }
  testDb.insert(schema.spaces).values({ id: 'space', name: 'space', ownerId: 'owner', createdAt: 1 }).run();
  for (const userId of ['owner', 'manager', 'member']) {
    testDb.insert(schema.spaceMembers).values({ spaceId: 'space', userId, joinedAt: 1 }).run();
  }
  testDb.insert(schema.channels).values([
    { id: 'chat', spaceId: 'space', name: 'chat', type: 'text', createdAt: 1 },
    { id: 'voice', spaceId: 'space', name: 'voice', type: 'voice', createdAt: 1 },
  ]).run();
  testDb.insert(schema.roles).values({ id: 'manager-role', spaceId: 'space', name: 'Manager', permissions: PermissionBits.MANAGE_MESSAGES.toString(), position: 1, createdAt: 1 }).run();
  testDb.insert(schema.roles).values({ id: 'space', spaceId: 'space', name: '@everyone', permissions: permissionsToString(DEFAULT_EVERYONE_PERMISSIONS), position: 0, createdAt: 1 }).run();
  testDb.insert(schema.memberRoles).values({ spaceId: 'space', userId: 'manager', roleId: 'manager-role' }).run();
  const { pinRoutes } = await import('./pins.js');
  app = Fastify();
  await app.register(pinRoutes);
  await app.register(searchRoutes);
});

afterEach(async () => {
  await app.close();
  sqlite.close();
});

const headers = (user = 'owner') => ({ authorization: user });
const as = (user: string) => { currentUserId = user; };
const msg = (id: string, userId = 'member') => {
  testDb.insert(schema.messages).values({ id, channelId: 'chat', userId, content: 'x', createdAt: 1 }).run();
};

describe('channel pins', () => {
  it('pins, lists oldest-first, and unpins', async () => {
    as('manager');
    msg('m1'); msg('m2');
    expect((await app.inject({ method: 'POST', url: '/api/channels/chat/pins', headers: headers('manager'), payload: { messageId: 'm2' } })).statusCode).toBe(201);
    expect((await app.inject({ method: 'POST', url: '/api/channels/chat/pins', headers: headers('manager'), payload: { messageId: 'm1' } })).statusCode).toBe(201);
    const list = await app.inject({ method: 'GET', url: '/api/channels/chat/pins', headers: headers('member') });
    expect(list.statusCode).toBe(200);
    expect(list.json().pins.map((p: { messageId: string }) => p.messageId)).toEqual(['m2', 'm1']);
    expect(sendToChannel).toHaveBeenCalledWith('space', 'chat', expect.objectContaining({ type: 'message_pinned', messageId: 'm1' }));
    const unpin = await app.inject({ method: 'DELETE', url: '/api/channels/chat/pins/m1', headers: headers('manager') });
    expect(unpin.statusCode).toBe(200);
    expect(sendToChannel).toHaveBeenCalledWith('space', 'chat', expect.objectContaining({ type: 'message_unpinned', messageId: 'm1' }));
  });

  it('pinning twice is idempotent', async () => {
    as('manager');
    msg('m1');
    expect((await app.inject({ method: 'POST', url: '/api/channels/chat/pins', headers: headers('manager'), payload: { messageId: 'm1' } })).statusCode).toBe(201);
    const again = await app.inject({ method: 'POST', url: '/api/channels/chat/pins', headers: headers('manager'), payload: { messageId: 'm1' } });
    expect(again.statusCode).toBe(200);
    expect(testDb.select().from(schema.pinnedMessages).all()).toHaveLength(1);
  });

  it('requires MANAGE_MESSAGES to pin; the pinner may unpin their own', async () => {
    msg('m1');
    as('member');
    expect((await app.inject({ method: 'POST', url: '/api/channels/chat/pins', headers: headers('member'), payload: { messageId: 'm1' } })).statusCode).toBe(403);
    as('manager');
    expect((await app.inject({ method: 'POST', url: '/api/channels/chat/pins', headers: headers('manager'), payload: { messageId: 'm1' } })).statusCode).toBe(201);
    // A member who did not pin and holds no MANAGE_MESSAGES cannot unpin.
    as('member');
    expect((await app.inject({ method: 'DELETE', url: '/api/channels/chat/pins/m1', headers: headers('member') })).statusCode).toBe(403);
  });

  it('refuses unknown channels, foreign messages and full boards', async () => {
    as('manager');
    expect((await app.inject({ method: 'POST', url: '/api/channels/nope/pins', headers: headers('manager'), payload: { messageId: 'm1' } })).statusCode).toBe(404);
    expect((await app.inject({ method: 'POST', url: '/api/channels/chat/pins', headers: headers('manager'), payload: { messageId: 'ghost' } })).statusCode).toBe(404);
    expect((await app.inject({ method: 'DELETE', url: '/api/channels/chat/pins/ghost', headers: headers('manager') })).statusCode).toBe(404);
    for (let i = 0; i < MAX_PINS_PER_CHANNEL; i++) {
      msg(`bulk-${i}`);
      testDb.insert(schema.pinnedMessages).values({ id: `p${i}`, channelId: 'chat', messageId: `bulk-${i}`, pinnedById: 'manager', createdAt: 1 }).run();
    }
    msg('extra');
    const full = await app.inject({ method: 'POST', url: '/api/channels/chat/pins', headers: headers('manager'), payload: { messageId: 'extra' } });
    expect(full.statusCode).toBe(409);
    expect(full.json().code).toBe('pin_limit_reached');
  });
});

const call = (user: string, method: 'GET' | 'POST' | 'DELETE', url: string, payload?: object) => {
  as(user);
  return app.inject({ method, url, ...(payload ? { payload } : {}) });
};

describe('pin notices', () => {
  it('stores one passive row per pin and sends it inside the pin event', async () => {
    msg('m1');
    await call('manager', 'POST', '/api/channels/chat/pins', { messageId: 'm1' });
    await call('manager', 'POST', '/api/channels/chat/pins', { messageId: 'm1' });
    const rows = testDb.select().from(schema.messages).all().filter((m) => m.type === 'system');
    expect(rows).toHaveLength(1);
    expect(JSON.parse(rows[0]!.content!)).toEqual({ event: 'message_pinned', messageId: 'm1' });
    expect(sendToChannel).toHaveBeenCalledTimes(1);
    expect(sendToChannel.mock.calls[0]![2]).toMatchObject({ type: 'message_pinned', systemMessage: { id: rows[0]!.id, userId: 'manager', type: 'system' } });
    expect(countChannelUnread('owner', 'chat', '0')).toBe(0);
    // A notice is not a message to pin.
    expect((await call('manager', 'POST', '/api/channels/chat/pins', { messageId: rows[0]!.id })).statusCode).toBe(400);
  });

  it('limits how fast one account pins', async () => {
    for (let i = 0; i <= PIN_LIMIT.capacity; i++) msg(`m${i}`);
    const codes: number[] = [];
    for (let i = 0; i <= PIN_LIMIT.capacity; i++) {
      codes.push((await call('manager', 'POST', '/api/channels/chat/pins', { messageId: `m${i}` })).statusCode);
    }
    expect(codes.at(-2)).toBe(201);
    expect(codes.at(-1)).toBe(429);
  });
});

describe('seen pins', () => {
  it('records how far each user has seen, forward only, and tells only them', async () => {
    msg('m1');
    const { pin } = (await call('manager', 'POST', '/api/channels/chat/pins', { messageId: 'm1' })).json();
    expect((await call('member', 'GET', '/api/channels/chat/pins')).json().seenAt).toBeNull();
    expect((await call('member', 'POST', '/api/channels/chat/pins/ack', { seenAt: pin.createdAt })).json()).toEqual({ seenAt: pin.createdAt });
    expect(sendToUser).toHaveBeenCalledWith('member', { type: 'pins_ack', channelId: 'chat', seenAt: pin.createdAt });
    expect((await call('member', 'POST', '/api/channels/chat/pins/ack', { seenAt: 5 })).json()).toEqual({ seenAt: pin.createdAt });
    // A client cannot mark pins of the future as seen.
    const future = (await call('member', 'POST', '/api/channels/chat/pins/ack', { seenAt: Date.now() + 1e9 })).json().seenAt;
    expect(future).toBeLessThanOrEqual(Date.now());
    expect((await call('member', 'POST', '/api/channels/chat/pins/ack', { seenAt: 'x' })).statusCode).toBe(400);
    expect((await call('member', 'GET', '/api/channels/chat/pins')).json().seenAt).toBe(future);
    expect((await call('manager', 'GET', '/api/channels/chat/pins')).json().seenAt).toBeNull();
    testDb.delete(schema.channels).where(eq(schema.channels.id, 'chat')).run();
    expect(testDb.select().from(schema.pinReadStates).all()).toEqual([]);
  });
});

describe('DM pins', () => {
  const dmMsg = (id: string, dmChannelId: string, userId: string, createdAt = 1) => {
    testDb.insert(schema.dmMessages).values({ id, dmChannelId, userId, content: `text ${id}`, createdAt }).run();
  };
  beforeEach(() => {
    testDb.insert(schema.dmChannels).values([{ id: 'dm', createdAt: 1 }, { id: 'group', ownerId: 'owner', createdAt: 1 }]).run();
    testDb.insert(schema.dmMembers).values([
      { dmChannelId: 'dm', userId: 'owner' }, { dmChannelId: 'dm', userId: 'member' },
      { dmChannelId: 'group', userId: 'owner' }, { dmChannelId: 'group', userId: 'member' },
    ]).run();
    dmMsg('1', 'dm', 'owner'); dmMsg('2', 'group', 'owner');
  });

  it.each([['dm', '1'], ['group', '2']])('lets any member of %s pin and unpin, and nobody else', async (dm, messageId) => {
    const url = `/api/dm/${dm}/pins`;
    for (const res of [await call('manager', 'GET', url), await call('manager', 'POST', url, { messageId }), await call('manager', 'POST', `${url}/ack`, { seenAt: 1 })]) {
      expect(res.statusCode).toBe(403);
      expect(res.json().code).toBe('not_dm_member');
    }
    expect((await call('member', 'POST', url, { messageId })).statusCode).toBe(201);
    expect((await call('member', 'POST', url, { messageId })).statusCode).toBe(200);
    const list = (await call('owner', 'GET', url)).json();
    expect(list.pins).toEqual([expect.objectContaining({ channelId: dm, messageId, pinnedById: 'member' })]);
    expect(list.pins[0].message).toMatchObject({ dmChannelId: dm, content: `text ${messageId}`, user: { id: 'owner' } });
    expect((await call('owner', 'DELETE', `${url}/${messageId}`)).statusCode).toBe(200);
    expect((await call('owner', 'DELETE', `${url}/${messageId}`)).statusCode).toBe(404);
    expect(sendToDmMembers.mock.calls.map(([to, event]) => [to, event.type])).toEqual([[dm, 'message_pinned'], [dm, 'message_unpinned']]);
  });

  it('keeps the notice out of unread counts and the sidebar preview, and does not reopen a closed DM', async () => {
    testDb.update(schema.dmMembers).set({ closed: 1 }).where(and(eq(schema.dmMembers.dmChannelId, 'dm'), eq(schema.dmMembers.userId, 'owner'))).run();
    await call('member', 'POST', '/api/dm/dm/pins', { messageId: '1' });
    const notice = testDb.select().from(schema.dmMessages).where(eq(schema.dmMessages.type, 'system')).get()!;
    expect(notice.dmChannelId).toBe('dm');
    expect(countDmUnread('owner', 'dm', '1')).toBe(0);
    expect(testDb.select().from(schema.dmMembers).where(eq(schema.dmMembers.closed, 1)).all()).toHaveLength(1);
    expect(loadOpenDmChannels(testDb, 'member').find((dm) => dm.id === 'dm')?.lastMessage?.id).toBe('1');
    const found = (await call('owner', 'GET', '/api/dm/dm/search?q=e')).json();
    expect(found.results.map((m: { id: string }) => m.id)).toEqual(['1']);
    // Any other system row still counts.
    testDb.insert(schema.dmMessages).values({ id: `${notice.id}0`, dmChannelId: 'dm', userId: 'member', type: 'system', content: '{"event":"icon_changed"}', createdAt: 1 }).run();
    expect(countDmUnread('owner', 'dm', '1')).toBe(1);
  });

  it('refuses a message of another conversation, and drops the pin with its message', async () => {
    expect((await call('owner', 'POST', '/api/dm/dm/pins', { messageId: '2' })).json().code).toBe('message_not_found');
    await call('owner', 'POST', '/api/dm/dm/pins', { messageId: '1' });
    testDb.delete(schema.dmMessages).where(eq(schema.dmMessages.id, '1')).run();
    expect((await call('owner', 'GET', '/api/dm/dm/pins')).json().pins).toEqual([]);
  });

  it('is read-only once the partner of a 1-on-1 deleted their account', async () => {
    await call('member', 'POST', '/api/dm/dm/pins', { messageId: '1' });
    await call('member', 'POST', '/api/dm/dm/pins/ack', { seenAt: 5 });
    tombstoneUser('member', { purgeContent: false });
    expect(testDb.select().from(schema.pinReadStates).all()).toEqual([]);
    expect((await call('owner', 'GET', '/api/dm/dm/pins')).json().pins).toHaveLength(1);
    expect((await call('owner', 'DELETE', '/api/dm/dm/pins/1')).json().code).toBe('recipient_deleted');
    expect((await call('owner', 'POST', '/api/dm/dm/pins', { messageId: '1' })).json().code).toBe('recipient_deleted');
  });
});
