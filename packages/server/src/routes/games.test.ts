import { createHash } from 'node:crypto';
import fs from 'node:fs/promises';
import http from 'node:http';
import type { AddressInfo } from 'node:net';
import os from 'node:os';
import path from 'node:path';
import { gzipSync } from 'node:zlib';
import Fastify, { type FastifyInstance } from 'fastify';
import rateLimit from '@fastify/rate-limit';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { GameInstallPreview, GameManifest } from '@veyvox/shared/src/games.js';
import { PermissionBits } from '@veyvox/shared/src/permissions.js';
import type { DB } from '../db/index.js';
import * as schema from '../db/schema.js';
import { createJunoTestDb, seedJunoTestDb } from '../games/gameTestDb.js';
import { GamePluginManager } from '../games/gamePluginManager.js';
import { settleGameRound } from '../games/gameProgression.js';

// Each test starts real Node processes, which a busy machine does slowly.
vi.setConfig({ testTimeout: 20_000 });

const testState = vi.hoisted(() => ({
  db: null as DB | null,
  adminUserIds: new Set<string>(),
  manageSpaceUserIds: new Set<string>(),
  memberUserIds: new Set<string>(),
  bannedUserIds: new Set<string>(),
  voiceChannelByUser: new Map<string, string>(),
  voiceWsReadyState: 1,
  sendToChannel: vi.fn(),
  sendToSpace: vi.fn(),
}));

vi.mock('../db/index.js', async () => {
  const actualSchema = await vi.importActual<typeof schema>('../db/schema.js');
  return {
    schema: actualSchema,
    getDb: () => {
      if (!testState.db) {
        throw new Error('Test DB not initialized');
      }
      return testState.db;
    },
  };
});

vi.mock('../utils/auth.js', () => ({
  authenticate: async (
    request: { userId: string; username: string; headers: Record<string, string | undefined> },
    reply: { code: (code: number) => { send: (body: unknown) => unknown } },
  ) => {
    const auth = request.headers.authorization;
    if (!auth) {
      return reply.code(401).send({ error: 'Unauthorized', code: 'unauthorized', statusCode: 401 });
    }
    const userId = auth.replace(/^Bearer\s+/i, '');
    request.userId = userId;
    request.username = userId;
  },
  requireAdmin: async (
    request: { userId: string },
    reply: { code: (code: number) => { send: (body: unknown) => unknown } },
  ) => {
    if (!testState.adminUserIds.has(request.userId)) {
      return reply.code(403).send({
        error: 'Only instance admins can perform this action',
        code: 'forbidden',
        statusCode: 403,
      });
    }
  },
}));

vi.mock('../utils/permissions.js', () => ({
  isMember: (_spaceId: string, userId: string) => testState.memberUserIds.has(userId),
  isBanned: (_spaceId: string, userId: string) => testState.bannedUserIds.has(userId),
  hasPermission: (userId: string, _spaceId: string, permission: bigint) => {
    if (permission === PermissionBits.MANAGE_SPACE) {
      return testState.manageSpaceUserIds.has(userId);
    }
    return testState.memberUserIds.has(userId);
  },
}));

vi.mock('../ws/handler.js', () => ({
  connectionManager: {
    getUserRoom: (userId: string) => {
      const roomId = testState.voiceChannelByUser.get(userId);
      return roomId ? { roomId } : undefined;
    },
    getVoiceWs: (userId: string) =>
      testState.voiceChannelByUser.has(userId) ? { readyState: testState.voiceWsReadyState } : undefined,
    sendToChannel: (...args: unknown[]) => testState.sendToChannel(...args),
    sendToSpace: (...args: unknown[]) => testState.sendToSpace(...args),
    setGameRoomLookup: () => {},
  },
}));

import { gamesRoutes } from './games.js';

interface TarEntrySpec {
  name: string;
  content?: Buffer | string;
  typeflag?: string;
}

function writeOctal(target: Buffer, offset: number, length: number, value: number): void {
  const encoded = value.toString(8).padStart(length - 1, '0');
  target.write(encoded, offset, length - 1, 'ascii');
  target[offset + length - 1] = 0;
}

function buildTarHeader(spec: { name: string; size: number; typeflag: string }): Buffer {
  const header = Buffer.alloc(512, 0);
  header.write(spec.name, 0, 100, 'utf8');
  writeOctal(header, 100, 8, spec.typeflag === '5' ? 0o755 : 0o644);
  writeOctal(header, 108, 8, 0);
  writeOctal(header, 116, 8, 0);
  writeOctal(header, 124, 12, spec.size);
  writeOctal(header, 136, 12, Math.floor(Date.now() / 1000));
  header.fill(0x20, 148, 156);
  header.write(spec.typeflag, 156, 1, 'ascii');
  header.write('ustar\0', 257, 6, 'ascii');
  header.write('00', 263, 2, 'ascii');

  let checksum = 0;
  for (let i = 0; i < 512; i += 1) {
    checksum += header[i]!;
  }
  const chksumStr = checksum.toString(8).padStart(6, '0');
  header.write(chksumStr, 148, 6, 'ascii');
  header[154] = 0;
  header[155] = 0x20;
  return header;
}

function buildTarGz(entries: TarEntrySpec[]): Buffer {
  const chunks: Buffer[] = [];
  for (const entry of entries) {
    const content =
      entry.content === undefined
        ? Buffer.alloc(0)
        : Buffer.isBuffer(entry.content)
          ? entry.content
          : Buffer.from(entry.content, 'utf8');
    const typeflag = entry.typeflag ?? '0';
    chunks.push(
      buildTarHeader({
        name: entry.name,
        size: content.byteLength,
        typeflag,
      }),
    );
    if (content.byteLength > 0) {
      chunks.push(content);
      const pad = (512 - (content.byteLength % 512)) % 512;
      if (pad > 0) chunks.push(Buffer.alloc(pad, 0));
    }
  }
  chunks.push(Buffer.alloc(1024, 0));
  return gzipSync(Buffer.concat(chunks));
}

function sha256Hex(buffer: Buffer): string {
  return createHash('sha256').update(buffer).digest('hex');
}

function buildTestPluginSource(versionLabel: string): string {
  return `
export function createGamePlugin(host) {
  const rooms = new Map();
  let counter = 0;

  return {
    createRoom(channelId, userId, body) {
      counter += 1;
      const roomId = '${versionLabel}-room-' + counter;
      const room = {
        roomId,
        channelId,
        hostId: userId,
        version: host.version,
        label: '${versionLabel}',
        moves: [],
        initialBody: body ?? null,
      };
      rooms.set(roomId, room);
      host.notifyChannel(channelId, roomId, true);
      return { roomId, result: { ...room } };
    },
    getState(roomId, channelId, userId) {
      const room = rooms.get(roomId);
      if (!room || room.channelId !== channelId) {
        return null;
      }
      return { ...room, viewerId: userId };
    },
    handleCommand(roomId, channelId, userId, body) {
      const room = rooms.get(roomId);
      if (!room || room.channelId !== channelId) {
        return { ok: false, reason: 'missing' };
      }
      if (body && typeof body === 'object' && body.type === 'close') {
        rooms.delete(roomId);
        host.notifyChannel(channelId, roomId, true);
        return { ok: true, closed: true, version: host.version };
      }
      room.moves.push({ userId, body });
      host.notifyChannel(channelId, roomId, false);
      return { ok: true, version: host.version, moves: room.moves.length };
    },
    listRooms(channelId) {
      const result = [];
      for (const room of rooms.values()) {
        if (room.channelId === channelId) {
          result.push({
            roomId: room.roomId,
            gameId: host.gameId,
            version: host.version,
            phase: 'lobby',
            playerCount: 1,
            maxPlayers: 6,
            hostId: room.hostId,
            hostName: room.hostId,
          });
        }
      }
      return result;
    },
    hasActiveRooms() {
      return rooms.size > 0;
    },
    tick() {},
    dispose() {
      rooms.clear();
    },
  };
}
`;
}

function createFixtureBundle(
  baseUrl: string,
  options: { id: string; version: string; label: string; bundlePath: string },
): { bundle: Buffer; manifest: GameManifest } {
  const bundle = buildTarGz([
    { name: 'server.mjs', content: buildTestPluginSource(options.label) },
    {
      name: 'web/index.html',
      content: `<!doctype html><html><body><h1>${options.id} ${options.version}</h1></body></html>`,
    },
    { name: 'web/icon.png', content: Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]) },
    { name: 'web/cover.png', content: Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]) },
  ]);

  const manifest: GameManifest = {
    schemaVersion: 1,
    id: options.id,
    name: 'Test Game',
    version: options.version,
    description: 'Fixture game for route tests',
    author: 'Veyvox Tests',
    license: 'MIT',
    minPlayers: 2,
    maxPlayers: 6,
    capabilities: { ranking: true, bots: false },
    bundle: {
      url: `${baseUrl}${options.bundlePath}`,
      sha256: sha256Hex(bundle),
      sizeBytes: bundle.byteLength,
    },
    entry: {
      server: 'server.mjs',
      client: 'web/index.html',
      icon: 'web/icon.png',
      cover: 'web/cover.png',
    },
  };

  return { bundle, manifest };
}

describe('gamesRoutes', () => {
  let tmpDir: string;
  let sqlite: ReturnType<typeof createJunoTestDb>['sqlite'];
  let db: DB;
  let server: http.Server;
  let baseUrl: string;
  let routesMap: Map<string, { status?: number; contentType: string; body: Buffer | string }>;
  let manager: GamePluginManager;
  let app: FastifyInstance;

  beforeEach(async () => {
    tmpDir = await fs.mkdtemp(path.join(os.tmpdir(), 'veyvox-games-routes-'));
    const created = createJunoTestDb();
    sqlite = created.sqlite;
    db = created.db;
    seedJunoTestDb(db);
    testState.db = db;

    testState.adminUserIds = new Set(['a']);
    testState.manageSpaceUserIds = new Set(['a']);
    testState.memberUserIds = new Set(['a', 'b']);
    testState.bannedUserIds = new Set();
    testState.voiceChannelByUser = new Map([
      ['a', 'voice'],
      ['b', 'voice'],
    ]);
    testState.voiceWsReadyState = 1;
    testState.sendToChannel.mockClear();
    testState.sendToSpace.mockClear();

    routesMap = new Map();
    server = http.createServer((req, res) => {
      const pathname = new URL(req.url ?? '/', 'http://127.0.0.1').pathname;
      const entry = routesMap.get(pathname);
      if (!entry) {
        res.writeHead(404);
        res.end('Not Found');
        return;
      }
      res.writeHead(entry.status ?? 200, { 'Content-Type': entry.contentType });
      res.end(entry.body);
    });
    await new Promise<void>((resolve) => {
      server.listen(0, '127.0.0.1', () => resolve());
    });
    const addr = server.address() as AddressInfo;
    baseUrl = `http://127.0.0.1:${addr.port}`;

    manager = new GamePluginManager({
      dataDir: path.join(tmpDir, 'games-data'),
      defaultJunoManifestUrl: '',
      autoUpdateIntervalMs: 0,
      allowLoopbackDev: true,
      getChannelSpaceId: (channelId) => (channelId === 'voice' ? 'space' : null),
      isUserInVoice: (channelId, userId) => testState.voiceChannelByUser.get(userId) === channelId,
      notifyChannel: (channelId, gameId, roomId, roomListChanged) => {
        testState.sendToChannel('space', channelId, {
          type: 'game_updated',
          channelId,
          gameId,
          roomId,
          ...(roomListChanged !== undefined ? { roomListChanged } : {}),
        });
      },
      log: { info: vi.fn(), warn: vi.fn(), error: vi.fn() },
      db,
    });
    await manager.boot();

    app = Fastify();
    await app.register(rateLimit, { global: false });
    await app.register(gamesRoutes, { manager });
  });

  afterEach(async () => {
    await app.close();
    await new Promise<void>((resolve) => server.close(() => resolve()));
    sqlite.close();
    await fs.rm(tmpDir, { recursive: true, force: true });
    testState.db = null;
  });

  async function registerFixture(id: string, version: string, label: string): Promise<string> {
    const bundlePath = `/${id}-${version}.tar.gz`;
    const manifestPath = `/${id}/manifest.json`;
    const { bundle, manifest } = createFixtureBundle(baseUrl, { id, version, label, bundlePath });
    routesMap.set(bundlePath, { contentType: 'application/gzip', body: bundle });
    routesMap.set(manifestPath, {
      contentType: 'application/json',
      body: JSON.stringify(manifest),
    });
    return `${baseUrl}${manifestPath}`;
  }

  it('enforces admin auth on /api/admin/games and supports install, settings patch, update, and remove', async () => {
    const manifestUrl = await registerFixture('alpha', '1.0.0', 'v1');

    // Non-admin gets 403
    const forbidden = await app.inject({
      method: 'GET',
      url: '/api/admin/games',
      headers: { authorization: 'Bearer b' },
    });
    expect(forbidden.statusCode).toBe(403);

    // Admin sees what it asks for, then installs exactly that
    const previewRes = await app.inject({
      method: 'POST',
      url: '/api/admin/games/preview',
      headers: { authorization: 'Bearer a' },
      payload: { manifestUrl },
    });
    expect(previewRes.statusCode).toBe(200);
    const { preview } = previewRes.json<{ preview: GameInstallPreview }>();
    expect(preview).toMatchObject({ id: 'alpha', version: '1.0.0' });
    expect(preview.permissions).toHaveLength(4);
    expect(manager.listInstalledGames()).toEqual([]);
    const otherManifest = await app.inject({
      method: 'POST',
      url: '/api/admin/games',
      headers: { authorization: 'Bearer a' },
      payload: { manifestUrl, manifestHash: '0'.repeat(64) },
    });
    expect(otherManifest.statusCode).toBe(409);
    expect(otherManifest.json().code).toBe('game_manifest_changed');

    const installRes = await app.inject({
      method: 'POST',
      url: '/api/admin/games',
      headers: { authorization: 'Bearer a' },
      payload: { manifestUrl, manifestHash: preview.manifestHash },
    });
    expect(installRes.statusCode).toBe(201);
    expect(installRes.json().game).toMatchObject({
      id: 'alpha',
      version: '1.0.0',
      status: 'installed',
      autoUpdate: true,
      enabledByDefault: true,
    });
    expect(testState.sendToSpace).toHaveBeenCalledWith('space', {
      type: 'space_games_updated',
      spaceId: 'space',
    });

    // List installed games
    const listRes = await app.inject({
      method: 'GET',
      url: '/api/admin/games',
      headers: { authorization: 'Bearer a' },
    });
    expect(listRes.statusCode).toBe(200);
    expect(listRes.json().games).toHaveLength(1);

    // Patch settings
    const patchRes = await app.inject({
      method: 'PATCH',
      url: '/api/admin/games/alpha',
      headers: { authorization: 'Bearer a' },
      payload: { autoUpdate: false, enabledByDefault: false },
    });
    expect(patchRes.statusCode).toBe(200);
    expect(patchRes.json().game).toMatchObject({
      autoUpdate: false,
      enabledByDefault: false,
    });

    // Update to 1.1.0
    await registerFixture('alpha', '1.1.0', 'v2');
    const updateRes = await app.inject({
      method: 'POST',
      url: '/api/admin/games/alpha/update',
      headers: { authorization: 'Bearer a' },
    });
    expect(updateRes.statusCode).toBe(200);
    expect(updateRes.json().game.version).toBe('1.1.0');

    // Turn it off for the instance, back on, then roll back
    const offRes = await app.inject({
      method: 'PATCH',
      url: '/api/admin/games/alpha',
      headers: { authorization: 'Bearer a' },
      payload: { disabled: true },
    });
    expect(offRes.json().game.disabled).toBe(true);
    const forbiddenRollback = await app.inject({
      method: 'POST',
      url: '/api/admin/games/alpha/rollback',
      headers: { authorization: 'Bearer b' },
    });
    expect(forbiddenRollback.statusCode).toBe(403);
    const rollbackRes = await app.inject({
      method: 'POST',
      url: '/api/admin/games/alpha/rollback',
      headers: { authorization: 'Bearer a' },
    });
    expect(rollbackRes.statusCode).toBe(200);
    expect(rollbackRes.json().game).toMatchObject({ version: '1.0.0', disabled: true, previousVersion: null });

    // Delete game
    const delRes = await app.inject({
      method: 'DELETE',
      url: '/api/admin/games/alpha',
      headers: { authorization: 'Bearer a' },
    });
    expect(delRes.statusCode).toBe(204);

    const listAfter = await app.inject({
      method: 'GET',
      url: '/api/admin/games',
      headers: { authorization: 'Bearer a' },
    });
    expect(listAfter.json().games).toHaveLength(0);
  });

  it('enforces MANAGE_SPACE on space game settings, hides disabled games from /available, and blocks room creation with 403 game_disabled', async () => {
    const manifestUrl = await registerFixture('beta', '1.0.0', 'v1');
    await manager.installFromManifest(manifestUrl);

    // Regular member without MANAGE_SPACE gets 403
    const forbidden = await app.inject({
      method: 'PATCH',
      url: '/api/spaces/space/games/beta',
      headers: { authorization: 'Bearer b' },
      payload: { enabled: false },
    });
    expect(forbidden.statusCode).toBe(403);

    // Space manager can list and disable the game
    const spaceGames = await app.inject({
      method: 'GET',
      url: '/api/spaces/space/games',
      headers: { authorization: 'Bearer a' },
    });
    expect(spaceGames.statusCode).toBe(200);
    expect(spaceGames.json().games[0]).toMatchObject({ id: 'beta', enabled: true });

    const disableRes = await app.inject({
      method: 'PATCH',
      url: '/api/spaces/space/games/beta',
      headers: { authorization: 'Bearer a' },
      payload: { enabled: false },
    });
    expect(disableRes.statusCode).toBe(200);
    expect(disableRes.json().game.enabled).toBe(false);
    expect(testState.sendToSpace).toHaveBeenCalledWith('space', {
      type: 'space_games_updated',
      spaceId: 'space',
    });

    // Disabled game disappears from /available
    const availRes = await app.inject({
      method: 'GET',
      url: '/api/spaces/space/games/available',
      headers: { authorization: 'Bearer b' },
    });
    expect(availRes.statusCode).toBe(200);
    expect(availRes.json().games).toEqual([]);

    // Creating a room for a disabled game fails with 403 game_disabled
    const createRes = await app.inject({
      method: 'POST',
      url: '/api/channels/voice/games/beta/rooms',
      headers: { authorization: 'Bearer b' },
      payload: {},
    });
    expect(createRes.statusCode).toBe(403);
    expect(createRes.json().code).toBe('game_disabled');
  });

  it('supports voice room create/GET/POST, multi-version pinned assets during draining, and voice gate', async () => {
    const manifestUrl = await registerFixture('gamma', '1.0.0', 'v1');
    await manager.installFromManifest(manifestUrl);

    // Must be in voice
    testState.voiceChannelByUser.delete('b');
    const notInVoice = await app.inject({
      method: 'POST',
      url: '/api/channels/voice/games/gamma/rooms',
      headers: { authorization: 'Bearer b' },
      payload: {},
    });
    expect(notInVoice.statusCode).toBe(403);
    expect(notInVoice.json().code).toBe('game_voice_required');
    testState.voiceChannelByUser.set('b', 'voice');

    // Create room on 1.0.0
    const createV1 = await app.inject({
      method: 'POST',
      url: '/api/channels/voice/games/gamma/rooms',
      headers: { authorization: 'Bearer a' },
      payload: { mode: 'quick' },
    });
    expect(createV1.statusCode).toBe(201);
    const { roomId: v1RoomId, version: v1Version } = createV1.json<{
      roomId: string;
      version: string;
    }>();
    expect(v1Version).toBe('1.0.0');

    // Update game to 1.1.0 while v1RoomId is active
    await registerFixture('gamma', '1.1.0', 'v2');
    await manager.updateGame('gamma');

    // Create new room on 1.1.0
    const createV2 = await app.inject({
      method: 'POST',
      url: '/api/channels/voice/games/gamma/rooms',
      headers: { authorization: 'Bearer b' },
      payload: {},
    });
    expect(createV2.statusCode).toBe(201);
    const { roomId: v2RoomId, version: v2Version } = createV2.json<{
      roomId: string;
      version: string;
    }>();
    expect(v2Version).toBe('1.1.0');

    // List channel rooms shows both versions
    const listRooms = await app.inject({
      method: 'GET',
      url: '/api/channels/voice/games',
      headers: { authorization: 'Bearer a' },
    });
    expect(listRooms.statusCode).toBe(200);
    expect(listRooms.json().rooms).toHaveLength(2);

    // Existing 1.0.0 room still accepts GET/POST and serves 1.0.0 assets
    const readV1 = await app.inject({
      method: 'GET',
      url: `/api/channels/voice/games/gamma/rooms/${v1RoomId}`,
      headers: { authorization: 'Bearer a' },
    });
    expect(readV1.statusCode).toBe(200);
    expect(readV1.headers['cache-control']).toBe('no-store');
    expect(readV1.json().version).toBe('1.0.0');

    const cmdV1 = await app.inject({
      method: 'POST',
      url: `/api/channels/voice/games/gamma/rooms/${v1RoomId}`,
      headers: { authorization: 'Bearer a' },
      payload: { type: 'move' },
    });
    expect(cmdV1.statusCode).toBe(200);
    expect(cmdV1.json()).toMatchObject({ ok: true, version: '1.0.0', moves: 1 });

    const v1Asset = await app.inject({
      method: 'GET',
      url: '/api/games/gamma/v/1.0.0/assets/index.html',
      headers: { host: 'chat.example.com' },
    });
    expect(v1Asset.statusCode).toBe(200);
    expect(v1Asset.body).toContain('gamma 1.0.0');

    const v2Asset = await app.inject({
      method: 'GET',
      url: '/api/games/gamma/v/1.1.0/assets/index.html',
      headers: { host: 'chat.example.com' },
    });
    expect(v2Asset.statusCode).toBe(200);
    expect(v2Asset.body).toContain('gamma 1.1.0');

    // Verify v2 room works too
    const readV2 = await app.inject({
      method: 'GET',
      url: `/api/channels/voice/games/gamma/rooms/${v2RoomId}`,
      headers: { authorization: 'Bearer b' },
    });
    expect(readV2.statusCode).toBe(200);
    expect(readV2.json().version).toBe('1.1.0');

    // Close v1 room: 1.0.0 stays only until the next update replaces it as the previous version
    const closeV1 = await app.inject({
      method: 'POST',
      url: `/api/channels/voice/games/gamma/rooms/${v1RoomId}`,
      headers: { authorization: 'Bearer a' },
      payload: { type: 'close' },
    });
    expect(closeV1.statusCode).toBe(200);
    await manager.tick();
    await registerFixture('gamma', '1.2.0', 'v3');
    await manager.updateGame('gamma');
    await manager.flushCleanups();

    const drainedAsset = await app.inject({
      method: 'GET',
      url: '/api/games/gamma/v/1.0.0/assets/index.html',
    });
    expect(drainedAsset.statusCode).toBe(404);
  });

  it('serves versioned assets with dedicated CSP headers and rejects path traversal with 404', async () => {
    const manifestUrl = await registerFixture('delta', '1.0.0', 'v1');
    await manager.installFromManifest(manifestUrl);

    const htmlRes = await app.inject({
      method: 'GET',
      url: '/api/games/delta/v/1.0.0/assets/index.html',
      headers: { host: 'games.example.org:3005' },
    });
    expect(htmlRes.statusCode).toBe(200);
    expect(htmlRes.headers['content-type']).toContain('text/html');
    expect(htmlRes.headers['x-content-type-options']).toBe('nosniff');
    expect(htmlRes.headers['cache-control']).toBe('no-cache');
    expect(htmlRes.headers['access-control-allow-origin']).toBe('*');
    expect(htmlRes.headers['x-frame-options']).toBe('SAMEORIGIN');

    const csp = String(htmlRes.headers['content-security-policy'] ?? '');
    expect(csp).toContain("frame-ancestors 'self'");
    expect(csp).toContain("script-src http://games.example.org:3005 'wasm-unsafe-eval'");
    expect(csp).toContain('img-src http://games.example.org:3005 data: blob:');
    expect(csp).toContain('media-src http://games.example.org:3005 data: blob:');
    expect(csp).toContain("connect-src 'none'");

    // Path traversal attempts return 404
    for (const badUrl of [
      '/api/games/delta/v/1.0.0/assets/../server.mjs',
      '/api/games/delta/v/1.0.0/assets/%2e%2e/server.mjs',
      '/api/games/delta/v/1.0.0/assets/..%2fserver.mjs',
    ]) {
      const res = await app.inject({ method: 'GET', url: badUrl });
      expect(res.statusCode).toBe(404);
    }

    // Icon and cover routes
    const iconRes = await app.inject({ method: 'GET', url: '/api/games/delta/icon' });
    expect(iconRes.statusCode).toBe(200);
    expect(iconRes.headers['content-type']).toBe('image/png');
    expect(iconRes.headers['x-content-type-options']).toBe('nosniff');
    expect(iconRes.headers['cache-control']).toBe('no-cache');

    const coverRes = await app.inject({ method: 'GET', url: '/api/games/delta/cover' });
    expect(coverRes.statusCode).toBe(200);
    expect(coverRes.headers['content-type']).toBe('image/png');
  });

  it('returns paginated game ranking for space members with Cache-Control: no-store', async () => {
    settleGameRound(
      'juno',
      {
        roundId: 'round-1',
        spaceId: 'space',
        channelId: 'voice',
        participants: [
          { userId: 'a', place: 1, score: 0, xp: 120, outcome: 'completed' },
          { userId: 'b', place: 2, score: 5, xp: 60, outcome: 'completed' },
        ],
      },
      db,
    );

    const res = await app.inject({
      method: 'GET',
      url: '/api/spaces/space/games/juno/ranking?limit=1&offset=0',
      headers: { authorization: 'Bearer b' },
    });
    expect(res.statusCode).toBe(200);
    expect(res.headers['cache-control']).toBe('no-store');
    const page = res.json();
    expect(page.gameId).toBe('juno');
    expect(page.total).toBe(2);
    expect(page.entries).toHaveLength(1);
    expect(page.entries[0].user.id).toBe('a');
    expect(page.entries[0].rank).toBe(1);
    expect(page.me.user.id).toBe('b');
    expect(page.me.rank).toBe(2);

    // Invalid query params return 400
    const badQuery = await app.inject({
      method: 'GET',
      url: '/api/spaces/space/games/juno/ranking?limit=100',
      headers: { authorization: 'Bearer b' },
    });
    expect(badQuery.statusCode).toBe(400);
  });

  it('enforces create rate limit (5/min) and command rate limit (60/min)', async () => {
    const manifestUrl = await registerFixture('epsilon', '1.0.0', 'v1');
    await manager.installFromManifest(manifestUrl);

    let lastRoomId = '';
    for (let i = 0; i < 5; i += 1) {
      const res = await app.inject({
        method: 'POST',
        url: '/api/channels/voice/games/epsilon/rooms',
        headers: { authorization: 'Bearer a' },
        payload: {},
      });
      expect(res.statusCode).toBe(201);
      lastRoomId = res.json().roomId;
    }

    const sixthCreate = await app.inject({
      method: 'POST',
      url: '/api/channels/voice/games/epsilon/rooms',
      headers: { authorization: 'Bearer a' },
      payload: {},
    });
    expect(sixthCreate.statusCode).toBe(429);

    for (let i = 0; i < 60; i += 1) {
      const res = await app.inject({
        method: 'POST',
        url: `/api/channels/voice/games/epsilon/rooms/${lastRoomId}`,
        headers: { authorization: 'Bearer a' },
        payload: { type: 'move' },
      });
      expect(res.statusCode).toBe(200);
    }

    const sixtyFirstCmd = await app.inject({
      method: 'POST',
      url: `/api/channels/voice/games/epsilon/rooms/${lastRoomId}`,
      headers: { authorization: 'Bearer a' },
      payload: { type: 'move' },
    });
    expect(sixtyFirstCmd.statusCode).toBe(429);
  });
});
