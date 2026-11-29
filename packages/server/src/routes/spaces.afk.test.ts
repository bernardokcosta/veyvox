import Database from 'better-sqlite3';
import { drizzle } from 'drizzle-orm/better-sqlite3';
import Fastify, { type FastifyInstance } from 'fastify';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { eq } from 'drizzle-orm';
import { TrackSource } from 'livekit-server-sdk';
import * as schema from '../db/schema.js';
import { hasPermission, PermissionBits } from '../utils/permissions.js';
import { setWorkerId } from '../utils/snowflake.js';
import { config } from '../config.js';

setWorkerId(1);
let sqlite: Database.Database;
let testDb: ReturnType<typeof drizzle<typeof schema>>;
let app: FastifyInstance;
let currentUserId = 'owner';
const sendToSpace = vi.fn();
const permissionMuted = vi.fn(() => false);
const getAllRooms = vi.fn(() => new Map());
vi.mock('../db/index.js', () => ({ getDb: () => testDb, getRawDb: () => sqlite, schema }));
vi.mock('../utils/auth.js', () => ({ authenticate: async (req: { userId?: string }) => { req.userId = currentUserId; } }));
vi.mock('../ws/handler.js', () => ({ connectionManager: {
  announceSpaceAccessChange: vi.fn(), sendToSpace: (...args: unknown[]) => sendToSpace(...args), getAllRooms: () => getAllRooms(),
  isBotSeat: () => false, isPermissionMuted: () => permissionMuted(), setPermissionMuted: vi.fn(),
} }));

beforeEach(async () => {
  sqlite = new Database(':memory:');
  sqlite.pragma('foreign_keys = ON');
  const migrationsDir = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '../../drizzle');
  for (const file of fs.readdirSync(migrationsDir).filter((f) => f.endsWith('.sql')).sort()) {
    sqlite.exec(fs.readFileSync(path.join(migrationsDir, file), 'utf8'));
  }
  testDb = drizzle(sqlite, { schema });
  currentUserId = 'owner';
  sendToSpace.mockClear();
  permissionMuted.mockReset();
  getAllRooms.mockReset();
  for (const id of ['owner', 'manager', 'member']) {
    testDb.insert(schema.users).values({ id, username: id, passwordHash: 'x', createdAt: 1 }).run();
  }
  testDb.insert(schema.spaces).values({ id: 'space', name: 'space', ownerId: 'owner', createdAt: 1 }).run();
  testDb.insert(schema.spaces).values({ id: 'other', name: 'other', ownerId: 'owner', createdAt: 1 }).run();
  for (const userId of ['owner', 'manager', 'member']) {
    testDb.insert(schema.spaceMembers).values({ spaceId: 'space', userId, joinedAt: 1 }).run();
  }
  testDb.insert(schema.channels).values([
    { id: 'voice', spaceId: 'space', name: 'voice', type: 'voice', createdAt: 1 },
    { id: 'text', spaceId: 'space', name: 'text', type: 'text', createdAt: 1 },
    { id: 'foreign-voice', spaceId: 'other', name: 'voice', type: 'voice', createdAt: 1 },
  ]).run();
  testDb.insert(schema.roles).values({ id: 'manager-role', spaceId: 'space', name: 'Manager', permissions: PermissionBits.MANAGE_SPACE.toString(), position: 1, createdAt: 1 }).run();
  testDb.insert(schema.memberRoles).values({ spaceId: 'space', userId: 'manager', roleId: 'manager-role' }).run();
  const { spaceRoutes } = await import('./spaces.js');
  app = Fastify();
  await app.register(spaceRoutes);
});

afterEach(async () => {
  vi.restoreAllMocks();
  await app.close();
  sqlite.close();
});

const patch = (body: Record<string, unknown>, user = 'owner') =>
  app.inject({ method: 'PATCH', url: '/api/spaces/space', headers: { authorization: user }, payload: body });

describe('space AFK settings', () => {
  it('defaults to disabled with a 300s timeout', async () => {
    const res = await app.inject({ method: 'PATCH', url: '/api/spaces/space', headers: { authorization: 'owner' }, payload: { name: 'space' } });
    expect(res.statusCode).toBe(200);
    expect(res.json()).toMatchObject({ afkChannelId: null, afkTimeoutSeconds: 300 });
  });

  it('sets a same-space voice channel and a listed timeout', async () => {
    const res = await patch({ afkChannelId: 'voice', afkTimeoutSeconds: 900 });
    expect(res.statusCode).toBe(200);
    expect(res.json()).toMatchObject({ afkChannelId: 'voice', afkTimeoutSeconds: 900 });
  });

  it('refuses text channels, foreign channels and unknown ids', async () => {
    for (const afkChannelId of ['text', 'foreign-voice', 'nope']) {
      const res = await patch({ afkChannelId });
      expect(res.statusCode).toBe(400);
      expect(res.json().code).toBe('space_afk_invalid_channel');
    }
  });

  it('refuses unlisted timeouts and non-numbers', async () => {
    for (const afkTimeoutSeconds of [0, 7, 61, 3601, 'fast', null]) {
      const res = await patch({ afkTimeoutSeconds });
      expect(res.statusCode).toBe(400);
      expect(res.json().code).toBe('space_afk_invalid_timeout');
    }
    for (const afkTimeoutSeconds of [60, 300, 900, 1800, 3600]) {
      expect((await patch({ afkTimeoutSeconds })).statusCode).toBe(200);
    }
  });

  it('null clears the channel and disables the feature', async () => {
    expect((await patch({ afkChannelId: 'voice' })).statusCode).toBe(200);
    const res = await patch({ afkChannelId: null });
    expect(res.statusCode).toBe(200);
    expect(res.json()).toMatchObject({ afkChannelId: null });
  });

  it('requires MANAGE_SPACE', async () => {
    currentUserId = 'member';
    const res = await app.inject({ method: 'PATCH', url: '/api/spaces/space', headers: { authorization: 'member' }, payload: { afkChannelId: 'voice' } });
    expect(res.statusCode).toBe(403);
  });

  it('denies SPEAK in AFK for everyone, including administrators and explicit overrides', async () => {
    testDb.update(schema.users).set({ isAdmin: 1 }).where(eq(schema.users.id, 'manager')).run();
    testDb.insert(schema.channelOverrides).values({
      channelId: 'voice', targetType: 'member', targetId: 'member', allow: PermissionBits.SPEAK.toString(), deny: '0',
    }).run();
    expect((await patch({ afkChannelId: 'voice' })).statusCode).toBe(200);
    for (const userId of ['owner', 'manager', 'member']) {
      expect(hasPermission(userId, 'space', PermissionBits.SPEAK, 'voice')).toBe(false);
    }
    expect(hasPermission('owner', 'space', PermissionBits.CONNECT, 'voice')).toBe(true);
    expect((await patch({ afkChannelId: null })).statusCode).toBe(200);
    expect(hasPermission('member', 'space', PermissionBits.SPEAK, 'voice')).toBe(true);
  });

  it('updates active LiveKit grants when designating and clearing the AFK room', async () => {
    const previous = { ...config.livekit };
    Object.assign(config.livekit, { url: 'ws://127.0.0.1:7880', apiKey: 'fixture', apiSecret: 'fixture' });
    const participants = [{
      identity: 'owner:owner', permission: { canSubscribe: true, canPublish: true },
      tracks: [{ source: TrackSource.MICROPHONE, sid: 'TR_fixture', muted: false }],
    }];
    const requests = vi.spyOn(globalThis, 'fetch').mockImplementation(async (input) => {
      if (String(input).endsWith('/ListRooms')) return Response.json({ rooms: [{ name: 'voice' }] });
      return Response.json(String(input).endsWith('/ListParticipants') ? { participants } : {});
    });
    const bodies = (method: string) => requests.mock.calls
      .filter(([input]) => String(input) === `http://127.0.0.1:7880/twirp/livekit.RoomService/${method}`)
      .map(([, options]) => JSON.parse(String(options?.body)));
    try {
      expect((await patch({ afkChannelId: 'voice' })).statusCode).toBe(200);
      expect(bodies('UpdateParticipant').at(-1)).toEqual({
        room: 'voice', identity: 'owner:owner',
        permission: { canSubscribe: true, canPublish: true, canPublishSources: ['SCREEN_SHARE', 'SCREEN_SHARE_AUDIO'] },
      });
      expect(bodies('MutePublishedTrack')).toEqual([{ room: 'voice', identity: 'owner:owner', trackSid: 'TR_fixture', muted: true }]);
      expect((await patch({ afkChannelId: null })).statusCode).toBe(200);
      expect(bodies('UpdateParticipant').at(-1)).toEqual({
        room: 'voice', identity: 'owner:owner',
        permission: { canSubscribe: true, canPublish: true,
          canPublishSources: ['MICROPHONE', 'CAMERA', 'SCREEN_SHARE', 'SCREEN_SHARE_AUDIO'] },
      });
      expect(bodies('MutePublishedTrack')).toHaveLength(1); // never override the user's own mute when restoring permission
    } finally {
      Object.assign(config.livekit, previous);
    }
  });

  it('sends RoomService requests through the configured LiveKit reverse-proxy path', async () => {
    const previous = { ...config.livekit };
    Object.assign(config.livekit, {
      url: 'wss://voice.example.invalid/livekit/', apiKey: 'fixture', apiSecret: 'fixture',
    });
    const requests = vi.spyOn(globalThis, 'fetch').mockImplementation(async (input) =>
      Response.json(String(input).endsWith('/ListRooms') ? { rooms: [{ name: 'voice' }] } : { participants: [] }));
    try {
      expect((await patch({ afkChannelId: 'voice' })).statusCode).toBe(200);
      expect(requests.mock.calls.map(([url]) => String(url))).toEqual([
        'https://voice.example.invalid/livekit/twirp/livekit.RoomService/ListRooms',
        'https://voice.example.invalid/livekit/twirp/livekit.RoomService/ListParticipants',
      ]);
    } finally {
      Object.assign(config.livekit, previous);
    }
  });

  it('retries both active rooms after a partial failure applying the AFK change', async () => {
    const previous = { ...config.livekit };
    Object.assign(config.livekit, { url: 'ws://127.0.0.1:7880', apiKey: 'fixture', apiSecret: 'fixture' });
    testDb.insert(schema.channels).values({ id: 'other-voice', spaceId: 'space', name: 'other-voice', type: 'voice', createdAt: 1 }).run();
    testDb.update(schema.spaces).set({ afkChannelId: 'other-voice' }).where(eq(schema.spaces.id, 'space')).run();
    const applied = new Map([
      ['voice', [TrackSource.MICROPHONE]],
      ['other-voice', [TrackSource.SCREEN_SHARE, TrackSource.SCREEN_SHARE_AUDIO]],
    ]);
    let failRestore = true;
    vi.spyOn(globalThis, 'fetch').mockImplementation(async (input, options) => {
      const body = JSON.parse(String(options?.body));
      switch (new URL(String(input)).pathname.split('/').at(-1)) {
        case 'ListRooms': return Response.json({ rooms: body.names.map((name: string) => ({ name })) });
        case 'ListParticipants': return Response.json({ participants: [{
          identity: 'owner:owner', permission: { canPublish: true, canPublishSources: applied.get(body.room) },
        }] });
        case 'UpdateParticipant':
          if (body.room === 'other-voice' && failRestore) return Response.json({ code: 'unavailable' }, { status: 503 });
          applied.set(body.room, body.permission.canPublishSources.map((source: keyof typeof TrackSource) => TrackSource[source]));
          return Response.json({});
        default: throw new Error('Unexpected RoomService request');
      }
    });
    try {
      expect((await patch({ afkChannelId: 'voice' })).statusCode).toBe(503);
      expect(applied.get('voice')).not.toContain(TrackSource.MICROPHONE);
      expect(applied.get('other-voice')).not.toContain(TrackSource.MICROPHONE);

      failRestore = false;
      expect((await patch({ afkChannelId: 'voice' })).statusCode).toBe(200);
      expect(applied.get('voice')).not.toContain(TrackSource.MICROPHONE);
      expect(applied.get('other-voice')).toContain(TrackSource.MICROPHONE);
    } finally {
      Object.assign(config.livekit, previous);
    }
  });

  it('announces the updated AFK setting before users rebroadcast their unmuted status', async () => {
    testDb.update(schema.spaces).set({ afkChannelId: 'voice' }).where(eq(schema.spaces.id, 'space')).run();
    permissionMuted.mockReturnValue(true);
    getAllRooms.mockReturnValue(new Map([['voice', {
      roomType: 'space', metadata: { spaceId: 'space' }, participants: new Set(['owner']),
    }]]));
    expect((await patch({ afkChannelId: null })).statusCode).toBe(200);
    expect(sendToSpace.mock.calls.map(([, event]) => event)).toMatchObject([
      { type: 'space_updated', space: { afkChannelId: null } },
      { type: 'voice_permission_muted', spaceId: 'space', userId: 'owner', muted: false },
    ]);
  });
});
