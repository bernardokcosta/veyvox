import { describe, it, expect, beforeEach, vi } from 'vitest';
import Fastify, { type FastifyInstance } from 'fastify';
import Database from 'better-sqlite3';
import { drizzle } from 'drizzle-orm/better-sqlite3';
import { eq } from 'drizzle-orm';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import * as schema from '../db/schema.js';
import { setWorkerId } from '../utils/snowflake.js';
import {
  PermissionBits,
  permissionsToString,
  overrideSetVersion,
} from '@veyvox/shared/src/permissions.js';

// A channel in a category follows it live, and `POST
// /channels/:id/overrides/sync` drops the channel's own overrides so it does
// again (permissions.md, "Channels synced with their category"). The sync is
// an override edit and is checked like one.

setWorkerId(1);
const __dirname = path.dirname(fileURLToPath(import.meta.url));

type TestDb = ReturnType<typeof drizzle<typeof schema>>;
let sqlite: Database.Database;
let testDb: TestDb;
let currentUserId = 'owner';

vi.mock('../db/index.js', () => ({
  getDb: () => testDb,
  getRawDb: () => sqlite,
  schema,
}));

vi.mock('../utils/auth.js', () => ({
  authenticate: async (req: { userId?: string }) => {
    req.userId = currentUserId;
  },
}));

interface SentEvent {
  type: string;
  channel?: { id: string; isPrivate?: boolean };
}

const sendToUser = vi.fn<(userId: string, event: SentEvent) => void>();
const checkVoicePermissions = vi.fn<(spaceId: string) => void>();

vi.mock('../ws/handler.js', () => ({
  connectionManager: {
    addUserSpace: vi.fn(),
    announceSpaceAccessChange: vi.fn(),
    sendToSpace: vi.fn(),
    sendToChannel: vi.fn(),
    sendToUser: (userId: string, event: SentEvent) => sendToUser(userId, event),
    pushSpaceVoiceState: vi.fn(),
    getUserSpaceEntries: () => new Map([
      ['owner', new Set([SPACE_ID])],
      ['plain', new Set([SPACE_ID])],
    ]).entries(),
  },
}));

vi.mock('../ws/events.js', () => ({
  checkVoicePermissions: (spaceId: string) => checkVoicePermissions(spaceId),
}));

function applyMigrations(db: Database.Database): void {
  const migrationsDir = path.resolve(__dirname, '../../drizzle');
  const files = fs.readdirSync(migrationsDir).filter(f => f.endsWith('.sql')).sort();
  for (const f of files) {
    const sqlText = fs.readFileSync(path.join(migrationsDir, f), 'utf8');
    for (const stmt of sqlText.split(/-->\s*statement-breakpoint/)) {
      const clean = stmt.trim();
      if (clean) db.exec(clean);
    }
  }
}

const SPACE_ID = 'space-1';
const CATEGORY_ID = 'category-1';
const CHANNEL_ID = 'channel-1';
const LOOSE_CHANNEL_ID = 'channel-loose';
const now = 1_700_000_000_000;

const VIEW = PermissionBits.VIEW_CHANNEL;
const SEND = PermissionBits.SEND_MESSAGES;
const EVERYONE_BITS = VIEW | SEND | PermissionBits.READ_MESSAGE_HISTORY;
// The lead manages roles and holds what @everyone holds, not MANAGE_MESSAGES.
const LEAD_BITS = PermissionBits.MANAGE_ROLES | PermissionBits.MANAGE_CHANNELS | EVERYONE_BITS;

let app: FastifyInstance;

function addUser(id: string, roleId?: string): void {
  testDb.insert(schema.users).values({ id, username: id, passwordHash: 'x', createdAt: now }).run();
  testDb.insert(schema.spaceMembers).values({ spaceId: SPACE_ID, userId: id, joinedAt: now }).run();
  if (roleId) testDb.insert(schema.memberRoles).values({ spaceId: SPACE_ID, userId: id, roleId }).run();
}

function as(userId: string): void {
  currentUserId = userId;
}

type Row = { targetType: string; targetId: string; allow: string; deny: string };

function categoryRow(targetType: string, targetId: string, allow: bigint, deny: bigint): void {
  testDb.insert(schema.categoryOverrides).values({
    categoryId: CATEGORY_ID,
    targetType,
    targetId,
    allow: permissionsToString(allow),
    deny: permissionsToString(deny),
  }).run();
}

function channelRow(targetType: string, targetId: string, allow: bigint, deny: bigint): void {
  testDb.insert(schema.channelOverrides).values({
    channelId: CHANNEL_ID,
    targetType,
    targetId,
    allow: permissionsToString(allow),
    deny: permissionsToString(deny),
  }).run();
}

function channelRows(channelId: string): Row[] {
  return testDb.select().from(schema.channelOverrides)
    .where(eq(schema.channelOverrides.channelId, channelId)).all()
    .map(({ targetType, targetId, allow, deny }) => ({ targetType, targetId, allow, deny }))
    .sort((a, b) => `${a.targetType}:${a.targetId}`.localeCompare(`${b.targetType}:${b.targetId}`));
}

beforeEach(async () => {
  sendToUser.mockClear();
  checkVoicePermissions.mockClear();
  sqlite = new Database(':memory:');
  sqlite.pragma('foreign_keys = ON');
  applyMigrations(sqlite);
  testDb = drizzle(sqlite, { schema });
  currentUserId = 'owner';

  testDb.insert(schema.users).values({ id: 'owner', username: 'owner', passwordHash: 'x', createdAt: now }).run();
  testDb.insert(schema.spaces).values({
    id: SPACE_ID, name: 'Space', ownerId: 'owner', inviteCode: 'code', visibility: 'public', createdAt: now,
  }).run();
  testDb.insert(schema.spaceMembers).values({ spaceId: SPACE_ID, userId: 'owner', joinedAt: now }).run();

  // Highest first: Top 3, Lead 2 (MANAGE_ROLES), Low 1, @everyone 0.
  testDb.insert(schema.roles).values([
    { id: SPACE_ID, spaceId: SPACE_ID, name: '@everyone', position: 0, permissions: permissionsToString(EVERYONE_BITS), createdAt: now },
    { id: 'r-top', spaceId: SPACE_ID, name: 'Top', position: 3, permissions: '0', createdAt: now },
    { id: 'r-lead', spaceId: SPACE_ID, name: 'Lead', position: 2, permissions: permissionsToString(LEAD_BITS), createdAt: now },
    { id: 'r-low', spaceId: SPACE_ID, name: 'Low', position: 1, permissions: '0', createdAt: now },
  ]).run();

  addUser('lead', 'r-lead');
  addUser('low', 'r-low');
  addUser('plain');

  testDb.insert(schema.channelCategories).values({ id: CATEGORY_ID, spaceId: SPACE_ID, name: 'staff', position: 0, createdAt: now }).run();
  testDb.insert(schema.channels).values([
    { id: CHANNEL_ID, spaceId: SPACE_ID, name: 'general', type: 'text', position: 0, categoryId: CATEGORY_ID, createdAt: now },
    { id: LOOSE_CHANNEL_ID, spaceId: SPACE_ID, name: 'loose', type: 'text', position: 1, categoryId: null, createdAt: now },
  ]).run();

  const { channelRoutes } = await import('./channels.js');
  app = Fastify();
  await app.register(channelRoutes);
});

type Res = Awaited<ReturnType<FastifyInstance['inject']>>;

function sync(channelId: string, payload?: Record<string, unknown>): Promise<Res> {
  return app.inject({
    method: 'POST',
    url: `/api/channels/${channelId}/overrides/sync`,
    payload: payload ?? { version: overrideSetVersion(channelRows(channelId)) },
  });
}

describe('POST /api/channels/:id/overrides/sync', () => {
  it('drops the channel overrides, so the channel follows the category', async () => {
    categoryRow('role', SPACE_ID, 0n, VIEW);
    categoryRow('role', 'r-low', VIEW, 0n);
    channelRow('role', 'r-low', SEND, 0n);
    channelRow('member', 'plain', VIEW, 0n);

    const res = await sync(CHANNEL_ID);
    expect(res.statusCode).toBe(200);
    expect(channelRows(CHANNEL_ID)).toEqual([]);
    expect(res.json<{ version: string }>().version).toBe(overrideSetVersion([]));
    expect(checkVoicePermissions).toHaveBeenCalledWith(SPACE_ID);
    // `plain` lost the member allow and the category denies @everyone: the channel goes away for them.
    expect(sendToUser).toHaveBeenCalledWith('plain', expect.objectContaining({ type: 'channel_deleted' }));
  });

  it('keeps following later category changes', async () => {
    const { hasPermission } = await import('../utils/permissions.js');
    channelRow('role', SPACE_ID, VIEW, 0n);
    expect((await sync(CHANNEL_ID)).statusCode).toBe(200);
    expect(hasPermission('plain', SPACE_ID, VIEW, CHANNEL_ID)).toBe(true);
    categoryRow('role', SPACE_ID, 0n, VIEW);
    expect(hasPermission('plain', SPACE_ID, VIEW, CHANNEL_ID)).toBe(false);
  });

  it('refuses a sync made from an outdated copy of the channel overrides', async () => {
    const stale = overrideSetVersion(channelRows(CHANNEL_ID));
    channelRow('role', 'r-low', SEND, 0n);

    const res = await sync(CHANNEL_ID, { version: stale });
    expect(res.statusCode).toBe(409);
    expect(res.json<{ code: string }>().code).toBe('overrides_conflict');
    expect(channelRows(CHANNEL_ID)).toHaveLength(1);
  });

  it('needs a version', async () => {
    const res = await sync(CHANNEL_ID, {});
    expect(res.statusCode).toBe(400);
    expect(res.json<{ code: string }>().code).toBe('validation_failed');
  });

  it('refuses a channel that is in no category', async () => {
    const res = await sync(LOOSE_CHANNEL_ID);
    expect(res.statusCode).toBe(400);
    expect(res.json<{ code: string }>().code).toBe('channel_not_in_category');
  });

  it('answers 404 for an unknown channel', async () => {
    const res = await sync('nope', { version: 'x' });
    expect(res.statusCode).toBe(404);
  });

  it('needs MANAGE_ROLES', async () => {
    as('low');
    const res = await sync(CHANNEL_ID);
    expect(res.statusCode).toBe(403);
    expect(res.json<{ code: string }>().code).toBe('missing_permission');
  });

  it('lets a manager drop rows on roles below them', async () => {
    channelRow('role', 'r-low', VIEW | SEND, 0n);
    as('lead');

    expect((await sync(CHANNEL_ID)).statusCode).toBe(200);
    expect(channelRows(CHANNEL_ID)).toEqual([]);
  });

  it('refuses to drop a row on a role at or above the manager (role hierarchy)', async () => {
    channelRow('role', 'r-top', 0n, SEND);
    channelRow('role', 'r-low', VIEW, 0n);
    as('lead');

    const res = await sync(CHANNEL_ID);
    expect(res.statusCode).toBe(403);
    expect(res.json<{ code: string }>().code).toBe('role_hierarchy');
    expect(channelRows(CHANNEL_ID)).toHaveLength(2);
  });

  it('does not check a row that repeats the category one', async () => {
    categoryRow('role', 'r-top', 0n, SEND);
    channelRow('role', 'r-top', 0n, SEND);
    channelRow('role', 'r-low', VIEW, 0n);
    as('lead');

    expect((await sync(CHANNEL_ID)).statusCode).toBe(200);
    expect(channelRows(CHANNEL_ID)).toEqual([]);
  });

  it('refuses to clear a bit the manager does not hold (held-bits rule)', async () => {
    channelRow('role', 'r-low', PermissionBits.MANAGE_MESSAGES, 0n);
    as('lead');

    const res = await sync(CHANNEL_ID);
    expect(res.statusCode).toBe(403);
    expect(res.json<{ code: string }>().code).toBe('cannot_change_unowned_permissions');
    expect(channelRows(CHANNEL_ID)).toHaveLength(1);
  });
});
