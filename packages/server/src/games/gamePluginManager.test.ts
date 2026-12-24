import { createHash, generateKeyPairSync, sign, type KeyObject } from 'node:crypto';
import fs from 'node:fs/promises';
import http from 'node:http';
import type { AddressInfo } from 'node:net';
import os from 'node:os';
import path from 'node:path';
import { gzipSync } from 'node:zlib';
import { eq } from 'drizzle-orm';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { GameManifest } from '@veyvox/shared/src/games.js';
import * as schema from '../db/schema.js';
import { createJunoTestDb, seedJunoTestDb } from './gameTestDb.js';
import { signedManifestText } from './manifestSignature.js';
import { GamePluginError } from './pluginTypes.js';
import { GamePluginManager, gamePluginStats } from './gamePluginManager.js';

// Each test starts real Node processes, which a busy machine does slowly.
vi.setConfig({ testTimeout: 20_000 });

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
  let disposed = false;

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
      return { ...room, viewerId: userId, disposed };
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
      if (body && body.type === 'pid') return process.pid;
      if (body && body.type === 'profiles') return host.getProfiles('space', ['a']);
      if (body && body.type === 'voice') return host.isUserInVoice(channelId, userId);
      if (body && body.type === 'crash') setTimeout(() => { throw new Error('boom'); });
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
      disposed = true;
      rooms.clear();
    },
  };
}
`;
}

function createBundleAndManifest(
  baseUrl: string,
  version: string,
  id = 'demo-game',
  extra: Partial<GameManifest> = {},
): { bundle: Buffer; manifest: GameManifest } {
  const bundle = buildTarGz([
    { name: 'server.mjs', content: buildTestPluginSource(`v${version}`) },
    { name: 'web/', typeflag: '5' },
    { name: 'web/index.html', content: `<!doctype html><h1>Demo ${version}</h1>` },
    { name: 'web/icon.png', content: Buffer.from(`icon-${version}`) },
    { name: 'web/cover.png', content: Buffer.from(`cover-${version}`) },
  ]);

  const manifest: GameManifest = {
    schemaVersion: 1,
    id,
    name: `Demo Game ${version}`,
    version,
    description: `Demo game version ${version}`,
    author: 'Veyvox Test',
    license: 'MIT',
    minPlayers: 2,
    maxPlayers: 6,
    capabilities: { ranking: true, bots: true },
    bundle: {
      url: `${baseUrl}/bundles/${id}-${version}.tar.gz`,
      sha256: sha256Hex(bundle),
      sizeBytes: bundle.byteLength,
    },
    entry: {
      server: 'server.mjs',
      client: 'web/index.html',
      icon: 'web/icon.png',
      cover: 'web/cover.png',
    },
    ...extra,
  };

  return { bundle, manifest };
}

async function exists(targetPath: string): Promise<boolean> {
  try {
    await fs.access(targetPath);
    return true;
  } catch {
    return false;
  }
}

describe.each(['process', 'inline'] as const)('GamePluginManager (%s)', (isolation) => {
  let tmpDir: string;
  let dbFixture: ReturnType<typeof createJunoTestDb>;
  let server: http.Server;
  let baseUrl: string;
  let currentManifest: GameManifest | null;
  let currentEtag: string;
  let extraManifests: Map<string, GameManifest>;
  let bundles: Map<string, Buffer>;
  let notifyChannel: ReturnType<
    typeof vi.fn<(channelId: string, gameId: string, roomId: string, roomListChanged?: boolean) => void>
  >;
  let managers: GamePluginManager[];

  beforeEach(async () => {
    tmpDir = await fs.mkdtemp(path.join(os.tmpdir(), 'veyvox-gpm-test-'));
    dbFixture = createJunoTestDb();
    seedJunoTestDb(dbFixture.db);
    dbFixture.db
      .insert(schema.instanceSettings)
      .values({ id: 1, defaultGamesSeeded: 0, updatedAt: Date.now() })
      .run();

    currentManifest = null;
    currentEtag = '"etag-1"';
    extraManifests = new Map();
    bundles = new Map();
    notifyChannel = vi.fn<(channelId: string, gameId: string, roomId: string, roomListChanged?: boolean) => void>();
    managers = [];

    server = http.createServer((req, res) => {
      const pathname = req.url ? new URL(req.url, 'http://127.0.0.1').pathname : '';
      if (pathname === '/manifest.json') {
        if (!currentManifest) {
          res.writeHead(404);
          res.end('Not found');
          return;
        }
        if (req.headers['if-none-match'] === currentEtag) {
          res.writeHead(304);
          res.end();
          return;
        }
        res.writeHead(200, {
          'Content-Type': 'application/json',
          ETag: currentEtag,
        });
        res.end(JSON.stringify(currentManifest));
        return;
      }

      const extra = extraManifests.get(pathname);
      if (extra) {
        res.writeHead(200, { 'Content-Type': 'application/json' });
        res.end(JSON.stringify(extra));
        return;
      }

      if (req.url?.startsWith('/bundles/')) {
        const key = req.url.slice('/bundles/'.length);
        const data = bundles.get(key);
        if (!data) {
          res.writeHead(404);
          res.end('Bundle not found');
          return;
        }
        res.writeHead(200, { 'Content-Type': 'application/gzip' });
        res.end(data);
        return;
      }

      res.writeHead(404);
      res.end('Not found');
    });

    await new Promise<void>((resolve) => {
      server.listen(0, '127.0.0.1', () => resolve());
    });
    const addr = server.address() as AddressInfo;
    baseUrl = `http://127.0.0.1:${addr.port}`;
  });

  afterEach(async () => {
    vi.restoreAllMocks();
    await Promise.all(managers.map((manager) => manager.dispose()));
    await new Promise<void>((resolve) => {
      server.close(() => resolve());
    });
    dbFixture.sqlite.close();
    await fs.rm(tmpDir, { recursive: true, force: true });
  });

  function createManager(overrides?: {
    defaultJunoManifestUrl?: string;
    defaultJolfManifestUrl?: string;
    autoUpdateIntervalMs?: number;
    idleStopMs?: number;
    onGamesChanged?: () => void;
    onRoomClosed?: (channelId: string, gameId: string, roomId: string) => void;
  }) {
    const manager = new GamePluginManager({
      dataDir: path.join(tmpDir, 'games'),
      defaultJunoManifestUrl: overrides?.defaultJunoManifestUrl ?? '',
      defaultJolfManifestUrl: overrides?.defaultJolfManifestUrl ?? '',
      autoUpdateIntervalMs: overrides?.autoUpdateIntervalMs ?? 60 * 60 * 1000,
      allowLoopbackDev: true,
      isolation,
      idleStopMs: overrides?.idleStopMs,
      onGamesChanged: overrides?.onGamesChanged,
      onRoomClosed: overrides?.onRoomClosed,
      getChannelSpaceId: (channelId) => (channelId === 'voice' ? 'space' : null),
      isUserInVoice: () => true,
      notifyChannel,
      log: {
        info: () => {},
        warn: () => {},
        error: () => {},
      },
      db: dbFixture.db,
    });
    managers.push(manager);
    return manager;
  }

  it('installs v1.0.0 from manifest, creates a room, reads state, runs commands, and resolves assets safely', async () => {
    const v1 = createBundleAndManifest(baseUrl, '1.0.0');
    currentManifest = v1.manifest;
    bundles.set('demo-game-1.0.0.tar.gz', v1.bundle);

    const manager = createManager();
    await manager.boot();

    const installed = await manager.installFromManifest(`${baseUrl}/manifest.json`);
    expect(installed.id).toBe('demo-game');
    expect(installed.version).toBe('1.0.0');
    expect(installed.status).toBe('installed');
    expect(installed.lastError).toBeNull();
    expect(installed.hasIcon).toBe(true);
    expect(installed.hasCover).toBe(true);

    const created = await manager.createRoom('voice', 'demo-game', 'a', { mode: 'classic' }, {});
    expect(created.version).toBe('1.0.0');
    expect(created.roomId).toBe('v1.0.0-room-1');

    const state = (await manager.readRoom('voice', 'demo-game', created.roomId, 'a', {})) as {
      label: string;
      viewerId: string;
    };
    expect(state.label).toBe('v1.0.0');
    expect(state.viewerId).toBe('a');

    const cmdResult = (await manager.commandRoom(
      'voice',
      'demo-game',
      created.roomId,
      'a',
      { type: 'move', card: 7 },
      {},
    )) as { ok: boolean; version: string; moves: number };
    expect(cmdResult).toEqual({ ok: true, version: '1.0.0', moves: 1 });

    const rooms = await manager.listChannelRooms('voice');
    expect(rooms).toHaveLength(1);
    expect(rooms[0]?.roomId).toBe('v1.0.0-room-1');
    expect(rooms[0]?.version).toBe('1.0.0');

    const indexAsset = manager.resolveAssetPath('demo-game', '1.0.0', 'index.html');
    expect(indexAsset).not.toBeNull();
    expect(await fs.readFile(indexAsset!, 'utf8')).toContain('Demo 1.0.0');

    expect(manager.resolveAssetPath('demo-game', '1.0.0', '../server.mjs')).toBeNull();
    expect(manager.resolveAssetPath('demo-game', '1.0.0', '/etc/passwd')).toBeNull();
    expect(manager.resolveAssetPath('demo-game', '9.9.9', 'index.html')).toBeNull();

    // Reject duplicate install with different manifest URL for same gameId
    await expect(
      manager.installFromManifest(`${baseUrl}/manifest.json?alt=1`),
    ).rejects.toMatchObject({ code: 'game_already_installed' });
  });

  it('drains v1.0.0 across live updates, keeps one previous version on disk and removes the older one', async () => {
    const v1 = createBundleAndManifest(baseUrl, '1.0.0');
    currentManifest = v1.manifest;
    bundles.set('demo-game-1.0.0.tar.gz', v1.bundle);

    const manager = createManager();
    await manager.boot();
    await manager.installFromManifest(`${baseUrl}/manifest.json`);

    const roomV1 = await manager.createRoom('voice', 'demo-game', 'a', {}, {});
    expect(roomV1.version).toBe('1.0.0');

    // Publish v1.1.0
    const v11 = createBundleAndManifest(baseUrl, '1.1.0');
    currentManifest = v11.manifest;
    currentEtag = '"etag-2"';
    bundles.set('demo-game-1.1.0.tar.gz', v11.bundle);

    const updated = await manager.updateGame('demo-game');
    expect(updated.version).toBe('1.1.0');
    expect(updated.status).toBe('installed');

    // New room uses v1.1.0
    const roomV11 = await manager.createRoom('voice', 'demo-game', 'b', {}, {});
    expect(roomV11.version).toBe('1.1.0');
    expect(roomV11.roomId).toBe('v1.1.0-room-1');

    // Existing v1.0.0 room still accepts commands and resolves v1.0.0 assets
    const v1Cmd = (await manager.commandRoom('voice', 'demo-game', roomV1.roomId, 'a', { type: 'move' }, {})) as {
      ok: boolean;
      version: string;
    };
    expect(v1Cmd).toMatchObject({ ok: true, version: '1.0.0' });

    const v1Asset = manager.resolveAssetPath('demo-game', '1.0.0', 'index.html');
    const v11Asset = manager.resolveAssetPath('demo-game', '1.1.0', 'index.html');
    expect(v1Asset).not.toBeNull();
    expect(v11Asset).not.toBeNull();
    expect(await fs.readFile(v1Asset!, 'utf8')).toContain('Demo 1.0.0');
    expect(await fs.readFile(v11Asset!, 'utf8')).toContain('Demo 1.1.0');

    // Both rooms appear in listChannelRooms
    expect((await manager.listChannelRooms('voice')).map((r) => `${r.roomId}@${r.version}`).sort()).toEqual([
      'v1.0.0-room-1@1.0.0',
      'v1.1.0-room-1@1.1.0',
    ]);

    const v1Dir = path.join(tmpDir, 'games', 'demo-game', '1.0.0');
    expect(await exists(v1Dir)).toBe(true);

    // Close the v1.0.0 room, then tick() to drain v1.0.0
    await manager.commandRoom('voice', 'demo-game', roomV1.roomId, 'a', { type: 'close' }, {});
    await manager.tick();
    await manager.flushCleanups();

    // Nothing runs on v1.0.0 any more, but it stays as the version to roll back to
    expect(await exists(v1Dir)).toBe(true);
    expect(manager.getInstalledGame('demo-game')?.previousVersion).toBe('1.0.0');
    expect(await manager.listChannelRooms('voice')).toHaveLength(1);

    const v12 = createBundleAndManifest(baseUrl, '1.2.0');
    currentManifest = v12.manifest;
    currentEtag = '"etag-3"';
    bundles.set('demo-game-1.2.0.tar.gz', v12.bundle);
    expect((await manager.updateGame('demo-game')).previousVersion).toBe('1.1.0');
    await manager.flushCleanups();

    // One previous version is kept, not two; v1.1.0 still has its room
    expect(manager.resolveAssetPath('demo-game', '1.0.0', 'index.html')).toBeNull();
    expect(await exists(v1Dir)).toBe(false);
    expect(manager.resolveAssetPath('demo-game', '1.1.0', 'index.html')).not.toBeNull();
    expect((await manager.listChannelRooms('voice'))).toHaveLength(1);
    expect((await manager.listChannelRooms('voice'))[0]?.version).toBe('1.1.0');
  });

  it('boots cleanly when default Juno manifest URL is unreachable and never re-seeds after removal', async () => {
    // Point to a closed/unreachable port or 404 URL
    const unreachableUrl = `${baseUrl}/nonexistent-juno-manifest.json`;
    const manager = createManager({ defaultJunoManifestUrl: unreachableUrl });

    await expect(manager.boot()).resolves.toBeUndefined();

    const settings = dbFixture.db
      .select()
      .from(schema.instanceSettings)
      .where(eq(schema.instanceSettings.id, 1))
      .get();
    expect(settings?.defaultGamesSeeded).toBe(1);

    const installed = manager.listInstalledGames();
    expect(installed).toHaveLength(1);
    expect(installed[0]?.id).toBe('juno');
    expect(installed[0]?.status).toBe('error');
    expect(installed[0]?.lastError).toBeTruthy();

    // Remove the game; a subsequent boot must NOT re-seed it
    await manager.removeGame('juno');
    expect(manager.listInstalledGames()).toHaveLength(0);
    await manager.dispose();

    const secondManager = createManager({ defaultJunoManifestUrl: unreachableUrl });
    await secondManager.boot();
    expect(secondManager.listInstalledGames()).toHaveLength(0);
  });

  it('seeds both Juno and Jolf on fresh install, upgrades existing instances without re-seeding removed Juno, and skips Jolf if already installed manually', async () => {
    const junoV1 = createBundleAndManifest(baseUrl, '1.0.0', 'juno');
    const jolfV1 = createBundleAndManifest(baseUrl, '0.4.2', 'jolf');
    extraManifests.set('/juno/manifest.json', junoV1.manifest);
    extraManifests.set('/jolf/manifest.json', jolfV1.manifest);
    bundles.set('juno-1.0.0.tar.gz', junoV1.bundle);
    bundles.set('jolf-0.4.2.tar.gz', jolfV1.bundle);

    // 1. Fresh install seeds both Juno (bit 1) and Jolf (bit 2) -> bitmask 3
    const fresh = createManager({
      defaultJunoManifestUrl: `${baseUrl}/juno/manifest.json`,
      defaultJolfManifestUrl: `${baseUrl}/jolf/manifest.json`,
    });
    await fresh.boot();

    expect(fresh.listInstalledGames().map((g) => g.id).sort()).toEqual(['jolf', 'juno']);
    const settingsAfterFresh = dbFixture.db
      .select()
      .from(schema.instanceSettings)
      .where(eq(schema.instanceSettings.id, 1))
      .get();
    expect(settingsAfterFresh?.defaultGamesSeeded).toBe(3);

    // Removing Jolf must not re-seed it on subsequent boots
    await fresh.removeGame('jolf');
    await fresh.dispose();

    const afterRemove = createManager({
      defaultJunoManifestUrl: `${baseUrl}/juno/manifest.json`,
      defaultJolfManifestUrl: `${baseUrl}/jolf/manifest.json`,
    });
    await afterRemove.boot();
    expect(afterRemove.listInstalledGames().map((g) => g.id)).toEqual(['juno']);
    await afterRemove.dispose();

    // 2. Simulate an existing pre-Jolf instance: defaultGamesSeeded = 1 (Juno was seeded & removed),
    //    and Jolf was NOT installed yet -> boot should seed ONLY Jolf and NOT re-seed Juno.
    await fs.rm(path.join(tmpDir, 'games'), { recursive: true, force: true });
    dbFixture.db.delete(schema.installedGames).run();
    dbFixture.db
      .update(schema.instanceSettings)
      .set({ defaultGamesSeeded: 1 })
      .where(eq(schema.instanceSettings.id, 1))
      .run();

    const upgraded = createManager({
      defaultJunoManifestUrl: `${baseUrl}/juno/manifest.json`,
      defaultJolfManifestUrl: `${baseUrl}/jolf/manifest.json`,
    });
    await upgraded.boot();
    expect(upgraded.listInstalledGames().map((g) => g.id)).toEqual(['jolf']);
    expect(upgraded.getInstalledGame('jolf')?.status).toBe('installed');
    await upgraded.dispose();

    // 3. Simulate an existing pre-Jolf instance where the admin ALREADY installed Jolf manually
    //    from a custom URL/version -> boot must NOT conflict or overwrite the existing Jolf row.
    await fs.rm(path.join(tmpDir, 'games'), { recursive: true, force: true });
    dbFixture.db.delete(schema.installedGames).run();
    dbFixture.db
      .update(schema.instanceSettings)
      .set({ defaultGamesSeeded: 1 })
      .where(eq(schema.instanceSettings.id, 1))
      .run();

    const manualJolf = createBundleAndManifest(baseUrl, '0.4.1', 'jolf');
    extraManifests.set('/custom/jolf-manifest.json', manualJolf.manifest);
    bundles.set('jolf-0.4.1.tar.gz', manualJolf.bundle);

    const preUpgrade = createManager();
    await preUpgrade.boot();
    await preUpgrade.installFromManifest(`${baseUrl}/custom/jolf-manifest.json`);
    await preUpgrade.dispose();

    const postUpgrade = createManager({
      defaultJunoManifestUrl: `${baseUrl}/juno/manifest.json`,
      defaultJolfManifestUrl: `${baseUrl}/jolf/manifest.json`,
    });
    await postUpgrade.boot();

    const jolfRow = postUpgrade.getInstalledGame('jolf');
    expect(jolfRow?.status).toBe('installed');
    expect(jolfRow?.version).toBe('0.4.1');
    expect(jolfRow?.manifestUrl).toBe(`${baseUrl}/custom/jolf-manifest.json`);
    expect(jolfRow?.lastError).toBeNull();
    expect(postUpgrade.listInstalledGames().map((g) => g.id)).toEqual(['jolf']);
    const settingsAfterManual = dbFixture.db
      .select()
      .from(schema.instanceSettings)
      .where(eq(schema.instanceSettings.id, 1))
      .get();
    expect(settingsAfterManual?.defaultGamesSeeded).toBe(3);
  });

  async function installAndUpdate(manager: GamePluginManager): Promise<void> {
    const v1 = createBundleAndManifest(baseUrl, '1.0.0');
    currentManifest = v1.manifest;
    bundles.set('demo-game-1.0.0.tar.gz', v1.bundle);
    await manager.installFromManifest(`${baseUrl}/manifest.json`);
    const v11 = createBundleAndManifest(baseUrl, '1.1.0');
    currentManifest = v11.manifest;
    currentEtag = '"etag-2"';
    bundles.set('demo-game-1.1.0.tar.gz', v11.bundle);
    await manager.updateGame('demo-game');
  }

  it('rolls back to the previous version after a restart, lets open rooms finish, and stays there', async () => {
    const first = createManager();
    await first.boot();
    await installAndUpdate(first);
    await first.dispose();

    const manager = createManager();
    await manager.boot();
    const roomV11 = await manager.createRoom('voice', 'demo-game', 'a', {}, {});
    expect(roomV11.version).toBe('1.1.0');

    const back = await manager.rollbackGame('demo-game');
    expect(back).toMatchObject({ version: '1.0.0', name: 'Demo Game 1.0.0', previousVersion: null, autoUpdate: false });
    expect((await manager.createRoom('voice', 'demo-game', 'b', {}, {})).version).toBe('1.0.0');
    expect(
      await manager.commandRoom('voice', 'demo-game', roomV11.roomId, 'a', { type: 'move' }, {}),
    ).toMatchObject({ ok: true, version: '1.1.0' });

    // Auto-update is off, so the version left behind does not come back by itself
    await manager.checkAutoUpdates();
    expect(manager.getInstalledGame('demo-game')?.version).toBe('1.0.0');
    await expect(manager.rollbackGame('demo-game')).rejects.toMatchObject({ code: 'game_update_failed' });

    // The admin can still update by hand, and the room that never closed survives it
    expect((await manager.updateGame('demo-game')).version).toBe('1.1.0');
    expect(
      await manager.commandRoom('voice', 'demo-game', roomV11.roomId, 'a', { type: 'move' }, {}),
    ).toMatchObject({ ok: true, moves: 2 });
  });

  it('finds a room by its channel while it is open, and reports each room that closes once', async () => {
    const v1 = createBundleAndManifest(baseUrl, '1.0.0');
    bundles.set('demo-game-1.0.0.tar.gz', v1.bundle);
    currentManifest = v1.manifest;
    const onRoomClosed = vi.fn();
    const manager = createManager({ onRoomClosed });
    await manager.installFromManifest(`${baseUrl}/manifest.json`);

    const first = await manager.createRoom('voice', 'demo-game', 'a', {}, {});
    const second = await manager.createRoom('voice', 'demo-game', 'a', {}, {});
    expect(manager.findRoom('voice', 'demo-game', first.roomId)).toEqual({
      gameId: 'demo-game', roomId: first.roomId, name: 'Demo Game 1.0.0',
    });
    expect(manager.findRoom('elsewhere', 'demo-game', first.roomId)).toBeNull();

    await manager.commandRoom('voice', 'demo-game', first.roomId, 'a', { type: 'close' }, {});
    await manager.tick();
    await manager.tick();
    expect(onRoomClosed.mock.calls).toEqual([['voice', 'demo-game', first.roomId]]);
    expect(manager.findRoom('voice', 'demo-game', first.roomId)).toBeNull();

    await manager.updateGameSettings('demo-game', { disabled: true });
    expect(onRoomClosed.mock.calls.slice(1)).toEqual([['voice', 'demo-game', second.roomId]]);
  });

  it('turns a game off for the whole instance and ends its rooms', async () => {
    const manager = createManager();
    await manager.boot();
    await installAndUpdate(manager);
    const room = await manager.createRoom('voice', 'demo-game', 'a', {}, {});
    manager.setSpaceGameEnabled('space', 'demo-game', true);
    notifyChannel.mockClear();

    expect((await manager.updateGameSettings('demo-game', { disabled: true })).disabled).toBe(true);
    expect(notifyChannel).toHaveBeenCalledWith('voice', 'demo-game', room.roomId, true);
    expect(manager.isGameEnabledInSpace('space', 'demo-game')).toBe(false);
    expect(manager.listSpaceGames('space')).toEqual([]);
    expect(await manager.listChannelRooms('voice')).toEqual([]);
    await expect(manager.readRoom('voice', 'demo-game', room.roomId, 'a', {})).rejects.toMatchObject({
      code: 'game_room_not_found',
    });
    await expect(manager.createRoom('voice', 'demo-game', 'a', {}, {})).rejects.toMatchObject({
      code: 'game_disabled',
    });

    // No new code arrives for a game that is off
    const v12 = createBundleAndManifest(baseUrl, '1.2.0');
    currentManifest = v12.manifest;
    currentEtag = '"etag-3"';
    bundles.set('demo-game-1.2.0.tar.gz', v12.bundle);
    await manager.checkAutoUpdates();
    expect(manager.getInstalledGame('demo-game')?.version).toBe('1.1.0');

    await manager.updateGameSettings('demo-game', { disabled: false });
    expect((await manager.createRoom('voice', 'demo-game', 'a', {}, {})).version).toBe('1.1.0');
  });

  it.runIf(isolation === 'process')('runs a process only while a room is open', async () => {
    const first = createManager();
    await first.boot();
    await installAndUpdate(first);
    await first.dispose();

    const starts = gamePluginStats.starts;
    const manager = createManager({ idleStopMs: 0 });
    await manager.boot();
    expect(await manager.listChannelRooms('voice')).toEqual([]);
    expect(gamePluginStats.starts).toBe(starts);

    // Two rooms asked for at once share one process
    const [one, two] = await Promise.all([
      manager.createRoom('voice', 'demo-game', 'a', {}, {}),
      manager.createRoom('voice', 'demo-game', 'b', {}, {}),
    ]);
    expect(gamePluginStats.starts).toBe(starts + 1);
    const pid = (await manager.commandRoom('voice', 'demo-game', one.roomId, 'a', { type: 'pid' }, {})) as number;
    expect(pid).not.toBe(process.pid);

    await manager.commandRoom('voice', 'demo-game', one.roomId, 'a', { type: 'close' }, {});
    await manager.tick();
    expect(() => process.kill(pid, 0)).not.toThrow();
    await manager.commandRoom('voice', 'demo-game', two.roomId, 'b', { type: 'close' }, {});
    await manager.tick();
    expect(() => process.kill(pid, 0)).toThrow();

    await manager.createRoom('voice', 'demo-game', 'a', {}, {});
    expect(gamePluginStats.starts).toBe(starts + 2);
  });

  it.runIf(isolation === 'process')('ends the rooms of a crashed game, waits before a restart and gives up after three crashes', async () => {
    const onGamesChanged = vi.fn<() => void>();
    const manager = createManager({ onGamesChanged });
    await manager.boot();
    await installAndUpdate(manager);
    let skew = 0;
    const realNow = Date.now;
    vi.spyOn(Date, 'now').mockImplementation(() => realNow() + skew);

    for (let crash = 1; crash <= 3; crash += 1) {
      const { roomId } = await manager.createRoom('voice', 'demo-game', 'a', {}, {});
      notifyChannel.mockClear();
      const crashes = gamePluginStats.crashes;
      await manager.commandRoom('voice', 'demo-game', roomId, 'a', { type: 'crash' }, {});
      await vi.waitFor(() => expect(gamePluginStats.crashes).toBe(crashes + 1));
      expect(notifyChannel).toHaveBeenLastCalledWith('voice', 'demo-game', roomId, true);
      await expect(manager.readRoom('voice', 'demo-game', roomId, 'a', {})).rejects.toMatchObject({
        code: 'game_room_not_found',
      });
      if (crash < 3) {
        await expect(manager.createRoom('voice', 'demo-game', 'a', {}, {})).rejects.toMatchObject({
          code: 'game_crashed',
        });
        skew += 5_000;
      }
    }

    expect(onGamesChanged).toHaveBeenCalledOnce();
    expect(manager.getInstalledGame('demo-game')).toMatchObject({
      status: 'error',
      lastError: expect.stringContaining('boom') as unknown,
      previousVersion: '1.0.0',
    });
    expect(manager.isGameEnabledInSpace('space', 'demo-game')).toBe(false);

    // Off and on again is the admin's way to try once more
    await manager.updateGameSettings('demo-game', { disabled: true });
    expect(await manager.updateGameSettings('demo-game', { disabled: false })).toMatchObject({
      status: 'installed',
      lastError: null,
    });
    expect((await manager.createRoom('voice', 'demo-game', 'a', {}, {})).version).toBe('1.1.0');
    // ...and so is the rollback
    expect((await manager.rollbackGame('demo-game')).version).toBe('1.0.0');
  });

  it('gives a game only what its manifest asks for, and waits for approval of more', async () => {
    const publish = (version: string, etag: string, permissions?: GameManifest['permissions']) => {
      const built = createBundleAndManifest(baseUrl, version, 'demo-game', permissions ? { permissions } : {});
      currentManifest = built.manifest;
      currentEtag = etag;
      bundles.set(`demo-game-${version}.tar.gz`, built.bundle);
    };
    const manager = createManager();
    await manager.boot();
    publish('1.0.0', '"p1"', ['voice.presence']);
    const installed = await manager.installFromManifest(`${baseUrl}/manifest.json`);
    expect(installed.permissions).toEqual(['voice.presence']);

    const command = async (roomId: string, type: string) =>
      manager.commandRoom('voice', 'demo-game', roomId, 'a', { type }, {});
    const { roomId } = await manager.createRoom('voice', 'demo-game', 'a', {}, {});
    expect(await command(roomId, 'voice')).toBe(true);
    await expect(command(roomId, 'profiles')).rejects.toThrow(/does not ask for the permission "profiles.read"/);

    // The automatic check only records it; nothing is downloaded or run
    publish('1.1.0', '"p2"', ['voice.presence', 'profiles.read', 'ranking.write']);
    await manager.checkAutoUpdates();
    const waiting = manager.getInstalledGame('demo-game');
    expect(waiting).toMatchObject({
      version: '1.0.0',
      lastError: null,
      pendingUpdate: { version: '1.1.0', permissions: ['profiles.read', 'ranking.write'] },
    });
    expect(await exists(path.join(tmpDir, 'games', 'demo-game', '1.1.0'))).toBe(false);

    // An approval covers what was shown, not what the manifest asks for by then
    expect((await manager.updateGame('demo-game', ['profiles.read'])).version).toBe('1.0.0');
    const updated = await manager.updateGame('demo-game', waiting?.pendingUpdate?.permissions);
    expect(updated).toMatchObject({
      version: '1.1.0',
      pendingUpdate: null,
      permissions: ['voice.presence', 'profiles.read', 'ranking.write'],
    });
    const second = await manager.createRoom('voice', 'demo-game', 'a', {}, {});
    expect(await command(second.roomId, 'profiles')).toMatchObject({ a: { username: 'a' } });
    // The room on the old version keeps the old permissions
    await expect(command(roomId, 'profiles')).rejects.toThrow(/profiles.read/);

    // What the client may offer follows the version of each room
    expect((await manager.listChannelRooms('voice')).map((room) => room.features)).toEqual([{}, {}]);

    // Asking for less needs no approval; dropping the declaration means asking for the first four
    publish('1.2.0', '"p3"', []);
    expect(await manager.updateGame('demo-game')).toMatchObject({ version: '1.2.0', permissions: [] });
    publish('1.3.0', '"p4"');
    expect((await manager.updateGame('demo-game')).pendingUpdate?.permissions).toHaveLength(4);

    publish('1.4.0', '"p5"', ['realtime.data']);
    expect((await manager.updateGame('demo-game')).pendingUpdate?.permissions).toEqual(['realtime.data']);
    await manager.updateGame('demo-game', ['realtime.data']);
    const realtime = await manager.createRoom('voice', 'demo-game', 'a', {}, {});
    expect(realtime.features).toEqual({ realtime: 1 });
    expect((await manager.listChannelRooms('voice')).filter((room) => room.features?.realtime).map((room) => room.roomId))
      .toEqual([realtime.roomId]);
  });

  it('pins the key of the first signed version and refuses updates without it', async () => {
    const publish = (version: string, signer?: { publicKey: KeyObject; privateKey: KeyObject }) => {
      const { bundle, manifest } = createBundleAndManifest(baseUrl, version);
      if (signer) {
        manifest.signature = {
          publicKey: signer.publicKey.export({ format: 'der', type: 'spki' }).toString('base64'),
          value: sign(null, Buffer.from(signedManifestText(manifest)), signer.privateKey).toString('base64'),
        };
      }
      currentManifest = manifest;
      currentEtag = `"${version}-${Math.random()}"`;
      bundles.set(`demo-game-${version}.tar.gz`, bundle);
    };
    const publisher = generateKeyPairSync('ed25519');
    const stranger = generateKeyPairSync('ed25519');
    const manager = createManager();
    await manager.boot();

    // A broken signature is worse than none
    publish('1.0.0', publisher);
    currentManifest!.signature!.value = sign(null, Buffer.from('other'), publisher.privateKey).toString('base64');
    await expect(manager.installFromManifest(`${baseUrl}/manifest.json`)).rejects.toMatchObject({
      code: 'game_manifest_invalid',
    });

    publish('1.0.0');
    expect((await manager.previewInstall(`${baseUrl}/manifest.json`)).signed).toBe(false);
    await manager.installFromManifest(`${baseUrl}/manifest.json`);
    publish('1.1.0', publisher);
    expect((await manager.updateGame('demo-game')).version).toBe('1.1.0');

    for (const signer of [undefined, stranger]) {
      publish('1.2.0', signer);
      await expect(manager.updateGame('demo-game')).rejects.toMatchObject({ code: 'game_update_failed' });
      expect(manager.getInstalledGame('demo-game')).toMatchObject({
        version: '1.1.0',
        status: 'installed',
        lastError: expect.stringContaining('not signed with the key') as unknown,
      });
    }
    // Going back to the unsigned version does not lift the pin
    await manager.rollbackGame('demo-game');
    publish('1.2.0');
    await expect(manager.updateGame('demo-game')).rejects.toMatchObject({ code: 'game_update_failed' });
    publish('1.2.0', publisher);
    expect((await manager.updateGame('demo-game')).version).toBe('1.2.0');
  });

  it('keeps updating a game installed before permissions existed', async () => {
    const manager = createManager();
    await manager.boot();
    await installAndUpdate(manager);
    dbFixture.db.update(schema.installedGames).set({ approvedPermissionsJson: null }).run();
    const v12 = createBundleAndManifest(baseUrl, '1.2.0');
    currentManifest = v12.manifest;
    currentEtag = '"etag-3"';
    bundles.set('demo-game-1.2.0.tar.gz', v12.bundle);
    await manager.checkAutoUpdates();
    expect(manager.getInstalledGame('demo-game')).toMatchObject({ version: '1.2.0', pendingUpdate: null });

    // It had all there was then, not what came later
    dbFixture.db.update(schema.installedGames).set({ approvedPermissionsJson: null }).run();
    expect(manager.getInstalledGame('demo-game')?.permissions).not.toContain('realtime.data');
    const v13 = createBundleAndManifest(baseUrl, '1.3.0', 'demo-game', { permissions: ['realtime.data'] });
    currentManifest = v13.manifest;
    currentEtag = '"etag-4"';
    bundles.set('demo-game-1.3.0.tar.gz', v13.bundle);
    await manager.checkAutoUpdates();
    expect(manager.getInstalledGame('demo-game')).toMatchObject({
      version: '1.2.0', pendingUpdate: { version: '1.3.0', permissions: ['realtime.data'] },
    });
  });

  it('inherits space enablement from enabledByDefault and applies per-space overrides', async () => {
    const v1 = createBundleAndManifest(baseUrl, '1.0.0');
    currentManifest = v1.manifest;
    bundles.set('demo-game-1.0.0.tar.gz', v1.bundle);

    const manager = createManager();
    await manager.boot();
    await manager.installFromManifest(`${baseUrl}/manifest.json`);

    // Enabled by default in both spaces
    expect(manager.isGameEnabledInSpace('space', 'demo-game')).toBe(true);
    expect(manager.isGameEnabledInSpace('other', 'demo-game')).toBe(true);
    expect(manager.listAvailableGamesForSpace('space').map((g) => g.id)).toEqual(['demo-game']);

    // Disable in 'space' only
    const updatedSpaceGame = manager.setSpaceGameEnabled('space', 'demo-game', false);
    expect(updatedSpaceGame.enabled).toBe(false);
    expect(manager.isGameEnabledInSpace('space', 'demo-game')).toBe(false);
    expect(manager.isGameEnabledInSpace('other', 'demo-game')).toBe(true);
    expect(manager.listAvailableGamesForSpace('space')).toEqual([]);

    // Creating a room in disabled space is rejected with game_disabled
    await expect(
      manager.createRoom('voice', 'demo-game', 'a', {}, {}),
    ).rejects.toBeInstanceOf(GamePluginError);
    await expect(
      manager.createRoom('voice', 'demo-game', 'a', {}, {}),
    ).rejects.toMatchObject({ code: 'game_disabled', statusCode: 403 });

    // Flip enabledByDefault to false: 'other' inherits false, 'space' explicit true override wins
    await manager.updateGameSettings('demo-game', { enabledByDefault: false });
    expect(manager.isGameEnabledInSpace('other', 'demo-game')).toBe(false);

    manager.setSpaceGameEnabled('space', 'demo-game', true);
    expect(manager.isGameEnabledInSpace('space', 'demo-game')).toBe(true);
    expect(manager.listSpaceGames('space')[0]?.enabled).toBe(true);
    expect(manager.listSpaceGames('other')[0]?.enabled).toBe(false);
  });

  it('reloads installed plugins on restart, preserves running version on update failure, and runs auto-updates', async () => {
    const v1 = createBundleAndManifest(baseUrl, '1.0.0');
    currentManifest = v1.manifest;
    bundles.set('demo-game-1.0.0.tar.gz', v1.bundle);

    const firstManager = createManager();
    await firstManager.boot();
    await firstManager.installFromManifest(`${baseUrl}/manifest.json`);
    await firstManager.dispose();

    // Restart with a fresh manager pointing at the same DB and dataDir
    const restarted = createManager();
    await restarted.boot();

    const room = await restarted.createRoom('voice', 'demo-game', 'a', {}, {});
    expect(room.version).toBe('1.0.0');

    // Break manifest endpoint -> updateGame fails but keeps v1.0.0 running and records lastError
    currentManifest = null;
    await expect(restarted.updateGame('demo-game')).rejects.toMatchObject({
      code: 'game_update_failed',
    });
    const afterFailure = restarted.getInstalledGame('demo-game');
    expect(afterFailure?.status).toBe('installed');
    expect(afterFailure?.version).toBe('1.0.0');
    expect(afterFailure?.lastError).toBeTruthy();

    // Existing room still works
    expect(await restarted.commandRoom('voice', 'demo-game', room.roomId, 'a', { type: 'move' }, {})).toMatchObject({
      ok: true,
      version: '1.0.0',
    });

    // Publish v1.2.0 and run checkAutoUpdates()
    const v12 = createBundleAndManifest(baseUrl, '1.2.0');
    currentManifest = v12.manifest;
    currentEtag = '"etag-3"';
    bundles.set('demo-game-1.2.0.tar.gz', v12.bundle);

    await restarted.checkAutoUpdates();
    const afterAutoUpdate = restarted.getInstalledGame('demo-game');
    expect(afterAutoUpdate?.version).toBe('1.2.0');
    expect(afterAutoUpdate?.lastError).toBeNull();
  });
});
