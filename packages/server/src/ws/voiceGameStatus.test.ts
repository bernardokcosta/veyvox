import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import Database from 'better-sqlite3';
import { drizzle } from 'drizzle-orm/better-sqlite3';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import type { VoiceGameRef } from '@veyvox/shared';
import { DEFAULT_EVERYONE_PERMISSIONS, PermissionBits } from '@veyvox/shared/src/permissions.js';
import * as schema from '../db/schema.js';
import { setWorkerId } from '../utils/snowflake.js';

setWorkerId(1);

const migrationsDir = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '../../drizzle');
let testDb: ReturnType<typeof drizzle<typeof schema>>;

vi.mock('../db/index.js', () => ({ getDb: () => testDb, schema }));

const SPACE = 'game-space';
const CHANNEL = 'game-voice';
const OTHER_CHANNEL = 'game-voice-2';
const JUNO = { gameId: 'juno', roomId: 'room-1' };
const FLAGS = { isMuted: false, isDeafened: false, isCameraOn: false, isScreenSharing: false };

interface Socket { readyState: number; send: ReturnType<typeof vi.fn> }
interface Frame { type: string; [key: string]: unknown }

let openRooms: Set<string>;
let sockets: Record<string, Socket>;
let cm: (typeof import('./handler.js'))['connectionManager'];
let handleClientEvent: (typeof import('./events.js'))['handleClientEvent'];

const frames = (id: string): Frame[] => sockets[id]!.send.mock.calls.map((call) => JSON.parse(String(call[0])) as Frame);
const lastStatus = (id: string) => frames(id).filter((frame) => frame.type === 'voice_status_update').at(-1);
const send = (id: string, event: Record<string, unknown>) =>
  handleClientEvent(event as never, id, id, sockets[id] as never);
const play = (id: string, game?: unknown) => send(id, { type: 'voice_status', ...FLAGS, game });

function seedUser(id: string): void {
  testDb.insert(schema.users).values({ id, username: id, passwordHash: 'x', createdAt: 1 }).run();
}

beforeEach(async () => {
  const sqlite = new Database(':memory:');
  testDb = drizzle(sqlite, { schema });
  for (const file of fs.readdirSync(migrationsDir).filter((name) => name.endsWith('.sql')).sort()) {
    for (const statement of fs.readFileSync(path.join(migrationsDir, file), 'utf8').split(/-->\s*statement-breakpoint/)) {
      if (statement.trim()) sqlite.exec(statement);
    }
  }
  for (const id of ['player', 'viewer', 'outsider']) seedUser(id);
  testDb.insert(schema.spaces).values({ id: SPACE, name: 'Space', ownerId: 'player', createdAt: 1 }).run();
  testDb.insert(schema.roles).values({
    id: SPACE, spaceId: SPACE, name: '@everyone', permissions: DEFAULT_EVERYONE_PERMISSIONS.toString(), createdAt: 1,
  }).run();
  for (const userId of ['player', 'viewer', 'outsider']) {
    testDb.insert(schema.spaceMembers).values({ spaceId: SPACE, userId, joinedAt: 1 }).run();
  }
  for (const id of [CHANNEL, OTHER_CHANNEL]) {
    testDb.insert(schema.channels).values({ id, spaceId: SPACE, name: id, type: 'voice', position: 0, createdAt: 1 }).run();
  }
  testDb.insert(schema.channelOverrides).values({
    channelId: CHANNEL, targetType: 'member', targetId: 'outsider', allow: '0', deny: PermissionBits.VIEW_CHANNEL.toString(),
  }).run();

  cm = (await import('./handler.js')).connectionManager;
  handleClientEvent = (await import('./events.js')).handleClientEvent;
  openRooms = new Set([`${CHANNEL}:juno:room-1`]);
  cm.setGameRoomLookup((channelId: string, room: VoiceGameRef) =>
    openRooms.has(`${channelId}:${room.gameId}:${room.roomId}`) ? { ...room, name: 'Juno' } : null);
  sockets = {};
  for (const id of ['player', 'viewer', 'outsider']) {
    sockets[id] = { readyState: 1, send: vi.fn() };
    cm.addConnection(id, sockets[id] as never);
    cm.addUserSpace(id, SPACE);
  }
  send('player', { type: 'voice_join', channelId: CHANNEL });
});

afterEach(() => {
  send('player', { type: 'voice_leave' });
  for (const socket of Object.values(sockets)) cm.removeConnection(socket as never);
});

describe('the game room in a voice status', () => {
  it('reaches everyone who sees the channel, with the name the server knows, and nobody else', () => {
    play('player', { ...JUNO, name: 'Something else' });
    expect(lastStatus('viewer')).toMatchObject({ userId: 'player', channelId: CHANNEL, game: { ...JUNO, name: 'Juno' } });
    expect(lastStatus('outsider')).toBeUndefined();
  });

  it('is in the snapshot of someone who connects later, and hidden with the channel', () => {
    play('player', JUNO);
    expect(cm.buildSpaceVoiceState(SPACE, 'viewer').voiceUserStates.player?.game).toEqual({ ...JUNO, name: 'Juno' });
    expect(cm.buildSpaceVoiceState(SPACE, 'outsider').voiceUserStates.player).toBeUndefined();
  });

  it('is gone with the next status that names none', () => {
    play('player', JUNO);
    play('player');
    expect(lastStatus('viewer')).not.toHaveProperty('game');
    expect(cm.getVoiceUserStatus('player')).not.toHaveProperty('game');
  });

  it.each([
    ['a room that is not open', { gameId: 'juno', roomId: 'made-up' }],
    ['a malformed value', { gameId: 7, roomId: ['room-1'] }],
    ['a plain string', 'juno'],
  ])('ignores %s', (_name, game) => {
    play('player', game);
    expect(lastStatus('viewer')).toMatchObject({ userId: 'player', isMuted: false });
    expect(lastStatus('viewer')).not.toHaveProperty('game');
  });

  it('ends for everyone when the room closes', () => {
    play('player', JUNO);
    openRooms.clear();
    cm.closeVoiceGameRoom(CHANNEL, { gameId: 'juno', roomId: 'another' });
    expect(lastStatus('viewer')).toHaveProperty('game');
    cm.closeVoiceGameRoom(CHANNEL, JUNO);
    expect(lastStatus('viewer')).toMatchObject({ userId: 'player', channelId: CHANNEL, ...FLAGS });
    expect(lastStatus('viewer')).not.toHaveProperty('game');
  });

  it('does not follow the player into another channel or out of voice', () => {
    play('player', JUNO);
    send('player', { type: 'voice_join', channelId: OTHER_CHANNEL });
    expect(lastStatus('viewer')).toMatchObject({ channelId: OTHER_CHANNEL });
    expect(lastStatus('viewer')).not.toHaveProperty('game');
    send('player', { type: 'voice_leave' });
    expect(cm.getVoiceUserStatus('player')).toBeUndefined();
  });

  it('is dropped when a moderator moves the player', () => {
    play('player', JUNO);
    send('player', { type: 'voice_leave' });
    send('viewer', { type: 'voice_join', channelId: CHANNEL });
    play('viewer', JUNO);
    send('player', { type: 'voice_move', userId: 'viewer', targetChannelId: OTHER_CHANNEL });
    expect(cm.getUserRoom('viewer')?.roomId).toBe(OTHER_CHANNEL);
    expect(cm.getVoiceUserStatus('viewer')).not.toHaveProperty('game');
    send('viewer', { type: 'voice_leave' });
  });
});
