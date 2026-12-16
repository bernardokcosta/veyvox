import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest';
import Database from 'better-sqlite3';
import { drizzle } from 'drizzle-orm/better-sqlite3';
import { eq } from 'drizzle-orm';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import * as schema from '../db/schema.js';
import { setWorkerId } from '../utils/snowflake.js';
import { DEFAULT_EVERYONE_PERMISSIONS } from '@veyvox/shared/src/permissions.js';

setWorkerId(1);

const __dirname = path.dirname(fileURLToPath(import.meta.url));
type TestDb = ReturnType<typeof drizzle<typeof schema>>;

let testDb: TestDb;

vi.mock('../db/index.js', () => ({
  getDb: () => testDb,
  schema,
}));

function applyMigrations(db: Database.Database): void {
  const migrationsDir = path.resolve(__dirname, '../../drizzle');
  const files = fs.readdirSync(migrationsDir).filter((f) => f.endsWith('.sql')).sort();
  for (const f of files) {
    const sql = fs.readFileSync(path.join(migrationsDir, f), 'utf8');
    const statements = sql.split(/-->\s*statement-breakpoint/);
    for (const stmt of statements) {
      const clean = stmt.trim();
      if (clean) db.exec(clean);
    }
  }
}

function seedUser(id: string): void {
  testDb.insert(schema.users).values({
    id,
    username: id,
    passwordHash: 'x',
    createdAt: Date.now(),
  }).run();
}

function seedSpace(spaceId: string, ownerId: string): void {
  seedUser(ownerId);
  testDb.insert(schema.spaces).values({
    id: spaceId,
    name: 'AFK Test Space',
    ownerId,
    createdAt: Date.now(),
  }).run();
  testDb.insert(schema.roles).values({
    id: spaceId,
    spaceId,
    name: '@everyone',
    permissions: DEFAULT_EVERYONE_PERMISSIONS.toString(),
    createdAt: Date.now(),
  }).run();
}

function seedMember(spaceId: string, userId: string): void {
  seedUser(userId);
  testDb.insert(schema.spaceMembers).values({
    spaceId,
    userId,
    joinedAt: Date.now(),
  }).run();
}

function seedChannel(id: string, spaceId: string): void {
  testDb.insert(schema.channels).values({
    id,
    spaceId,
    name: id,
    type: 'voice',
    position: 0,
    createdAt: Date.now(),
  }).run();
}

function fakeWs(): { readyState: number; send: ReturnType<typeof vi.fn> } {
  return { readyState: 1, send: vi.fn() };
}

function sentEvents(ws: { send: ReturnType<typeof vi.fn> }): Array<Record<string, unknown>> {
  return ws.send.mock.calls.map((c) => JSON.parse(String(c[0])) as Record<string, unknown>);
}

beforeEach(() => {
  const sqlite = new Database(':memory:');
  testDb = drizzle(sqlite, { schema });
  applyMigrations(sqlite);
});

afterEach(async () => {
  const { connectionManager } = await import('./handler.js');
  connectionManager.leaveCurrentRoom('u-afk');
  connectionManager.removeUserSpace('u-afk', 'sp-afk');
  connectionManager.removeUserSpace('owner', 'sp-afk');
  vi.restoreAllMocks();
});

describe('AFK voice channel permission mute lifecycle', () => {
  it('mutes a user when joining the AFK channel and broadcasts unmute when switching to a normal voice channel or leaving', async () => {
    const { connectionManager: cm } = await import('./handler.js');
    const { handleClientEvent } = await import('./events.js');

    const spaceId = 'sp-afk';
    const afkCh = 'vc-afk';
    const normalCh = 'vc-normal';

    seedSpace(spaceId, 'owner');
    seedMember(spaceId, 'u-afk');
    seedChannel(afkCh, spaceId);
    seedChannel(normalCh, spaceId);
    testDb.update(schema.spaces).set({ afkChannelId: afkCh }).where(eq(schema.spaces.id, spaceId)).run();

    const userWs = fakeWs();
    const observerWs = fakeWs();
    cm.addConnection('u-afk', userWs as never);
    cm.addConnection('owner', observerWs as never);
    cm.addUserSpace('u-afk', spaceId);
    cm.addUserSpace('owner', spaceId);

    // 1. Join AFK channel -> must be force-muted via voice_permission_muted { muted: true }
    handleClientEvent({ type: 'voice_join', channelId: afkCh }, 'u-afk', 'u-afk', userWs as never);

    expect(cm.isPermissionMuted(spaceId, 'u-afk')).toBe(true);
    const afkMuteEvents = sentEvents(userWs).filter((e) => e.type === 'voice_permission_muted');
    expect(afkMuteEvents).toEqual([
      { type: 'voice_permission_muted', userId: 'u-afk', spaceId, muted: true },
    ]);
    expect(sentEvents(observerWs).filter((e) => e.type === 'voice_permission_muted')).toEqual([
      { type: 'voice_permission_muted', userId: 'u-afk', spaceId, muted: true },
    ]);

    userWs.send.mockClear();
    observerWs.send.mockClear();

    // 2. Switch from AFK channel to a normal voice channel -> must broadcast muted: false
    handleClientEvent({ type: 'voice_join', channelId: normalCh }, 'u-afk', 'u-afk', userWs as never);

    expect(cm.isPermissionMuted(spaceId, 'u-afk')).toBe(false);
    expect(sentEvents(userWs).filter((e) => e.type === 'voice_permission_muted')).toEqual([
      { type: 'voice_permission_muted', userId: 'u-afk', spaceId, muted: false },
    ]);
    expect(sentEvents(observerWs).filter((e) => e.type === 'voice_permission_muted')).toEqual([
      { type: 'voice_permission_muted', userId: 'u-afk', spaceId, muted: false },
    ]);

    userWs.send.mockClear();
    observerWs.send.mockClear();

    // 3. Re-enter AFK channel -> must be force-muted again
    handleClientEvent({ type: 'voice_join', channelId: afkCh }, 'u-afk', 'u-afk', userWs as never);
    expect(cm.isPermissionMuted(spaceId, 'u-afk')).toBe(true);
    expect(sentEvents(userWs).filter((e) => e.type === 'voice_permission_muted')).toEqual([
      { type: 'voice_permission_muted', userId: 'u-afk', spaceId, muted: true },
    ]);

    userWs.send.mockClear();
    observerWs.send.mockClear();

    // 4. Leave voice completely from AFK -> must broadcast muted: false
    handleClientEvent({ type: 'voice_leave' }, 'u-afk', 'u-afk', userWs as never);
    expect(cm.isPermissionMuted(spaceId, 'u-afk')).toBe(false);
    expect(sentEvents(userWs).filter((e) => e.type === 'voice_permission_muted')).toEqual([
      { type: 'voice_permission_muted', userId: 'u-afk', spaceId, muted: false },
    ]);
    expect(sentEvents(observerWs).filter((e) => e.type === 'voice_permission_muted')).toEqual([
      { type: 'voice_permission_muted', userId: 'u-afk', spaceId, muted: false },
    ]);
  });
});
