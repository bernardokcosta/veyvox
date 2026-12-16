import fs from 'node:fs/promises';
import path from 'node:path';
import { pathToFileURL } from 'node:url';
import { and, asc, eq } from 'drizzle-orm';
import {
  compareSemver,
  GAME_ID_PATTERN,
  validateGameManifest,
  type AvailableGameInfo,
  type GameCapabilities,
  type GameManifest,
  type GameRoomSummary,
  type InstalledGameInfo,
  type SpaceGameInfo,
} from '@veyvox/shared/src/games.js';
import { getDb, schema, type DB } from '../db/index.js';
import { downloadAndExtractBundle, fetchGameManifest } from './bundleInstaller.js';
import { getSanitizedSpaceProfiles, readGameRanking, settleGameRound } from './gameProgression.js';
import {
  GamePluginError,
  type GameHostContext,
  type GameHostLogger,
  type GamePluginFactory,
  type VeyvoxGameServerPlugin,
} from './pluginTypes.js';

const STORED_MANIFEST_FILENAME = '.veyvox-manifest.json';
const TICK_INTERVAL_MS = 1000;

/**
 * Bitmask stored in `instance_settings.default_games_seeded`.
 * Existing instances that already seeded Juno have value `1` (bit 0).
 * Adding a new default game allocates the next bit so upgrades seed the
 * new game without re-seeding previously removed defaults.
 */
const DEFAULT_GAME_SEED_BIT = {
  juno: 1 << 0,
  jolf: 1 << 1,
} as const;

export interface GamePluginManagerOptions {
  dataDir: string;
  defaultJunoManifestUrl: string;
  defaultJolfManifestUrl?: string;
  autoUpdateIntervalMs: number;
  allowLoopbackDev?: boolean;
  getChannelSpaceId: (channelId: string) => string | null;
  isUserInVoice: (channelId: string, userId: string) => boolean;
  notifyChannel: (channelId: string, gameId: string, roomId: string, roomListChanged?: boolean) => void;
  log?: GameHostLogger;
  db?: DB;
}

interface LoadedPluginVersion {
  version: string;
  dir: string;
  serverEntry: string;
  clientEntry: string;
  iconEntry: string | null;
  coverEntry: string | null;
  plugin: VeyvoxGameServerPlugin;
}

interface ManagedGameRuntime {
  gameId: string;
  activeVersion: string;
  loadedVersions: Map<string, LoadedPluginVersion>;
}

interface RoomAffinityEntry {
  channelId: string;
  gameId: string;
  roomId: string;
  version: string;
}

interface EntryPathsSpec {
  server: string;
  client: string;
  icon: string | null;
  cover: string | null;
}

type InstalledGameRow = typeof schema.installedGames.$inferSelect;

const DEFAULT_LOGGER: GameHostLogger = {
  info: (message, meta) => {
    if (meta) {
      console.log(`[games] ${message}`, meta);
    } else {
      console.log(`[games] ${message}`);
    }
  },
  warn: (message, meta) => {
    if (meta) {
      console.warn(`[games] ${message}`, meta);
    } else {
      console.warn(`[games] ${message}`);
    }
  },
  error: (message, meta) => {
    if (meta) {
      console.error(`[games] ${message}`, meta);
    } else {
      console.error(`[games] ${message}`);
    }
  },
};

function roomAffinityKey(channelId: string, gameId: string, roomId: string): string {
  return `${channelId}\0${gameId}\0${roomId}`;
}

function errorToMessage(err: unknown): string {
  if (err instanceof Error) return err.message;
  return String(err);
}

function parseCapabilities(raw: string): GameCapabilities {
  try {
    const parsed: unknown = JSON.parse(raw);
    if (typeof parsed !== 'object' || parsed === null || Array.isArray(parsed)) {
      return {};
    }
    const obj = parsed as Record<string, unknown>;
    const capabilities: GameCapabilities = {};
    if (typeof obj.ranking === 'boolean') capabilities.ranking = obj.ranking;
    if (typeof obj.bots === 'boolean') capabilities.bots = obj.bots;
    return capabilities;
  } catch {
    return {};
  }
}

function toInstalledGameInfo(row: InstalledGameRow): InstalledGameInfo {
  return {
    id: row.id,
    manifestUrl: row.manifestUrl,
    name: row.name,
    version: row.version,
    description: row.description,
    author: row.author,
    license: row.license,
    homepage: row.homepage ?? null,
    minPlayers: row.minPlayers,
    maxPlayers: row.maxPlayers,
    capabilities: parseCapabilities(row.capabilitiesJson),
    autoUpdate: row.autoUpdate === 1,
    enabledByDefault: row.enabledByDefault === 1,
    status: row.status,
    lastError: row.lastError ?? null,
    installedAt: new Date(row.installedAt).toISOString(),
    updatedAt: new Date(row.updatedAt).toISOString(),
    lastCheckedAt: row.lastCheckedAt !== null ? new Date(row.lastCheckedAt).toISOString() : null,
    hasIcon: Boolean(row.iconPath),
    hasCover: Boolean(row.coverPath),
  };
}

function toSpaceGameInfo(row: InstalledGameRow, enabled: boolean): SpaceGameInfo {
  return {
    id: row.id,
    name: row.name,
    version: row.version,
    description: row.description,
    author: row.author,
    minPlayers: row.minPlayers,
    maxPlayers: row.maxPlayers,
    capabilities: parseCapabilities(row.capabilitiesJson),
    enabled,
    enabledByDefault: row.enabledByDefault === 1,
    status: row.status,
    iconUrl: `/api/games/${row.id}/icon?v=${encodeURIComponent(row.version)}`,
    coverUrl: `/api/games/${row.id}/cover?v=${encodeURIComponent(row.version)}`,
  };
}

function resolveContainedPath(rootDir: string, relativePath: string): string | null {
  if (typeof relativePath !== 'string' || relativePath.length === 0) return null;
  if (relativePath.includes('\0') || relativePath.includes('\\')) return null;
  if (relativePath.startsWith('/')) return null;
  if (/^[a-zA-Z]:/.test(relativePath)) return null;

  const segments = relativePath.split('/');
  for (const segment of segments) {
    if (segment === '' || segment === '.' || segment === '..' || segment.includes(':')) {
      return null;
    }
  }

  const resolvedRoot = path.resolve(rootDir);
  const resolvedTarget = path.resolve(resolvedRoot, ...segments);
  const rel = path.relative(resolvedRoot, resolvedTarget);
  if (rel === '' || rel.startsWith('..') || path.isAbsolute(rel)) {
    return null;
  }
  return resolvedTarget;
}

function isValidPluginInstance(value: unknown): value is VeyvoxGameServerPlugin {
  if (typeof value !== 'object' || value === null) return false;
  const candidate = value as Record<string, unknown>;
  return (
    typeof candidate.createRoom === 'function' &&
    typeof candidate.getState === 'function' &&
    typeof candidate.handleCommand === 'function' &&
    typeof candidate.listRooms === 'function' &&
    typeof candidate.tick === 'function' &&
    typeof candidate.dispose === 'function'
  );
}

function isValidHttpUrl(raw: string): boolean {
  try {
    const parsed = new URL(raw);
    return parsed.protocol === 'http:' || parsed.protocol === 'https:';
  } catch {
    return false;
  }
}

export class GamePluginManager {
  private readonly options: GamePluginManagerOptions;
  private readonly log: GameHostLogger;
  private readonly dataDir: string;
  private readonly allowLoopbackDev: boolean;
  private readonly games = new Map<string, ManagedGameRuntime>();
  private readonly roomAffinities = new Map<string, RoomAffinityEntry>();
  private readonly pendingCleanups = new Set<Promise<void>>();
  private tickTimer: ReturnType<typeof setInterval> | null = null;
  private autoUpdateTimer: ReturnType<typeof setInterval> | null = null;
  private disposed = false;

  constructor(options: GamePluginManagerOptions) {
    this.options = options;
    this.log = options.log ?? DEFAULT_LOGGER;
    this.dataDir = path.resolve(options.dataDir);
    this.allowLoopbackDev = options.allowLoopbackDev ?? false;
  }

  private get db(): DB {
    return this.options.db ?? getDb();
  }

  async boot(): Promise<void> {
    this.disposed = false;
    await fs.mkdir(this.dataDir, { recursive: true });

    await this.seedDefaultGamesOnce();

    const installedRows = this.db
      .select()
      .from(schema.installedGames)
      .where(eq(schema.installedGames.status, 'installed'))
      .orderBy(asc(schema.installedGames.installedAt))
      .all();

    for (const row of installedRows) {
      if (this.games.has(row.id)) continue;
      const versionDir = this.versionDir(row.id, row.version);
      try {
        const entries = await this.readStoredEntries(versionDir, row);
        const loaded = await this.loadPluginVersion(row.id, row.version, versionDir, entries);
        this.games.set(row.id, {
          gameId: row.id,
          activeVersion: row.version,
          loadedVersions: new Map([[row.version, loaded]]),
        });
      } catch (err) {
        const message = errorToMessage(err);
        this.log.error(`Failed to load installed game "${row.id}" v${row.version} at boot`, {
          gameId: row.id,
          version: row.version,
          error: message,
        });
        this.db
          .update(schema.installedGames)
          .set({
            status: 'error',
            lastError: message,
            updatedAt: Date.now(),
          })
          .where(eq(schema.installedGames.id, row.id))
          .run();
      }
    }

    this.startTimers();
  }

  async installFromManifest(manifestUrl: string): Promise<InstalledGameInfo> {
    if (!isValidHttpUrl(manifestUrl)) {
      throw new GamePluginError('game_manifest_invalid', 'Manifest URL must be http or https', 400);
    }

    let fetched: Awaited<ReturnType<typeof fetchGameManifest>>;
    try {
      fetched = await fetchGameManifest(manifestUrl, {
        allowLoopbackDev: this.allowLoopbackDev,
      });
    } catch (err) {
      throw new GamePluginError('game_manifest_invalid', errorToMessage(err), 400);
    }

    if (fetched.status !== 'ok') {
      throw new GamePluginError('game_manifest_invalid', 'Manifest returned unexpected 304 response', 400);
    }

    const { manifest, etag } = fetched;

    const existingById = this.db
      .select()
      .from(schema.installedGames)
      .where(eq(schema.installedGames.id, manifest.id))
      .get();

    if (existingById) {
      if (existingById.manifestUrl !== manifestUrl || existingById.status === 'installed') {
        throw new GamePluginError(
          'game_already_installed',
          `Game "${manifest.id}" is already installed`,
          409,
        );
      }
    }

    const existingByUrl = this.db
      .select()
      .from(schema.installedGames)
      .where(eq(schema.installedGames.manifestUrl, manifestUrl))
      .get();

    if (existingByUrl && existingByUrl.id !== manifest.id) {
      throw new GamePluginError(
        'game_already_installed',
        `Manifest URL is already registered for game "${existingByUrl.id}"`,
        409,
      );
    }

    const versionDir = this.versionDir(manifest.id, manifest.version);
    try {
      await downloadAndExtractBundle(manifest, versionDir, {
        allowLoopbackDev: this.allowLoopbackDev,
      });
    } catch (err) {
      throw new GamePluginError('game_bundle_invalid', errorToMessage(err), 400);
    }

    await this.writeStoredManifest(versionDir, manifest);

    let loaded: LoadedPluginVersion;
    try {
      loaded = await this.loadPluginVersion(manifest.id, manifest.version, versionDir, {
        server: manifest.entry.server,
        client: manifest.entry.client,
        icon: manifest.entry.icon,
        cover: manifest.entry.cover,
      });
    } catch (err) {
      await fs.rm(versionDir, { recursive: true, force: true }).catch(() => {});
      throw new GamePluginError('game_bundle_invalid', errorToMessage(err), 400);
    }

    const now = Date.now();
    if (existingById) {
      this.db
        .update(schema.installedGames)
        .set({
          manifestUrl,
          name: manifest.name,
          version: manifest.version,
          description: manifest.description,
          author: manifest.author,
          license: manifest.license,
          homepage: manifest.homepage ?? null,
          minPlayers: manifest.minPlayers,
          maxPlayers: manifest.maxPlayers,
          iconPath: manifest.entry.icon,
          coverPath: manifest.entry.cover,
          capabilitiesJson: JSON.stringify(manifest.capabilities),
          bundleSha256: manifest.bundle.sha256,
          status: 'installed',
          lastError: null,
          manifestEtag: etag,
          updatedAt: now,
          lastCheckedAt: now,
        })
        .where(eq(schema.installedGames.id, manifest.id))
        .run();
    } else {
      this.db
        .insert(schema.installedGames)
        .values({
          id: manifest.id,
          manifestUrl,
          name: manifest.name,
          version: manifest.version,
          description: manifest.description,
          author: manifest.author,
          license: manifest.license,
          homepage: manifest.homepage ?? null,
          minPlayers: manifest.minPlayers,
          maxPlayers: manifest.maxPlayers,
          iconPath: manifest.entry.icon,
          coverPath: manifest.entry.cover,
          capabilitiesJson: JSON.stringify(manifest.capabilities),
          bundleSha256: manifest.bundle.sha256,
          autoUpdate: 1,
          enabledByDefault: 1,
          status: 'installed',
          lastError: null,
          manifestEtag: etag,
          installedAt: now,
          updatedAt: now,
          lastCheckedAt: now,
        })
        .run();
    }

    this.games.set(manifest.id, {
      gameId: manifest.id,
      activeVersion: manifest.version,
      loadedVersions: new Map([[manifest.version, loaded]]),
    });

    const saved = this.getInstalledGame(manifest.id);
    if (!saved) {
      throw new GamePluginError('game_not_found', `Game "${manifest.id}" disappeared after install`, 500);
    }
    return saved;
  }

  async updateGame(gameId: string): Promise<InstalledGameInfo> {
    const row = this.db
      .select()
      .from(schema.installedGames)
      .where(eq(schema.installedGames.id, gameId))
      .get();

    if (!row) {
      throw new GamePluginError('game_not_found', `Game "${gameId}" is not installed`, 404);
    }

    const now = Date.now();
    let fetched: Awaited<ReturnType<typeof fetchGameManifest>>;
    try {
      fetched = await fetchGameManifest(row.manifestUrl, {
        etag: row.status === 'installed' ? row.manifestEtag : null,
        allowLoopbackDev: this.allowLoopbackDev,
      });
    } catch (err) {
      const message = errorToMessage(err);
      this.recordCheckError(gameId, message, now);
      throw new GamePluginError('game_update_failed', message, 502);
    }

    if (fetched.status === 'not_modified') {
      this.db
        .update(schema.installedGames)
        .set({ lastCheckedAt: now })
        .where(eq(schema.installedGames.id, gameId))
        .run();
      return this.requireInstalledGame(gameId);
    }

    const { manifest, etag } = fetched;
    if (manifest.id !== gameId) {
      const message = `Manifest id "${manifest.id}" does not match installed game "${gameId}"`;
      this.recordCheckError(gameId, message, now);
      throw new GamePluginError('game_update_failed', message, 400);
    }

    const isRecoveringFromError = row.status !== 'installed' || !this.games.has(gameId);
    if (!isRecoveringFromError && compareSemver(manifest.version, row.version) <= 0) {
      this.db
        .update(schema.installedGames)
        .set({ lastCheckedAt: now, manifestEtag: etag })
        .where(eq(schema.installedGames.id, gameId))
        .run();
      return this.requireInstalledGame(gameId);
    }

    const newVersionDir = this.versionDir(gameId, manifest.version);
    try {
      await downloadAndExtractBundle(manifest, newVersionDir, {
        allowLoopbackDev: this.allowLoopbackDev,
      });
    } catch (err) {
      const message = errorToMessage(err);
      this.recordCheckError(gameId, message, now);
      throw new GamePluginError('game_update_failed', message, 502);
    }

    await this.writeStoredManifest(newVersionDir, manifest);

    let loaded: LoadedPluginVersion;
    try {
      loaded = await this.loadPluginVersion(gameId, manifest.version, newVersionDir, {
        server: manifest.entry.server,
        client: manifest.entry.client,
        icon: manifest.entry.icon,
        cover: manifest.entry.cover,
      });
    } catch (err) {
      await fs.rm(newVersionDir, { recursive: true, force: true }).catch(() => {});
      const message = errorToMessage(err);
      this.recordCheckError(gameId, message, now);
      throw new GamePluginError('game_update_failed', message, 500);
    }

    const updatedAt = Date.now();
    this.db
      .update(schema.installedGames)
      .set({
        name: manifest.name,
        version: manifest.version,
        description: manifest.description,
        author: manifest.author,
        license: manifest.license,
        homepage: manifest.homepage ?? null,
        minPlayers: manifest.minPlayers,
        maxPlayers: manifest.maxPlayers,
        iconPath: manifest.entry.icon,
        coverPath: manifest.entry.cover,
        capabilitiesJson: JSON.stringify(manifest.capabilities),
        bundleSha256: manifest.bundle.sha256,
        status: 'installed',
        lastError: null,
        manifestEtag: etag,
        updatedAt,
        lastCheckedAt: updatedAt,
      })
      .where(eq(schema.installedGames.id, gameId))
      .run();

    const runtime = this.games.get(gameId);
    if (!runtime) {
      this.games.set(gameId, {
        gameId,
        activeVersion: manifest.version,
        loadedVersions: new Map([[manifest.version, loaded]]),
      });
    } else {
      runtime.loadedVersions.set(manifest.version, loaded);
      runtime.activeVersion = manifest.version;
      this.drainIdleVersionsForGame(runtime);
      await this.flushCleanups();
    }

    return this.requireInstalledGame(gameId);
  }

  async checkAutoUpdates(): Promise<void> {
    const autoUpdateRows = this.db
      .select({ id: schema.installedGames.id })
      .from(schema.installedGames)
      .where(eq(schema.installedGames.autoUpdate, 1))
      .all();

    for (const row of autoUpdateRows) {
      if (this.disposed) break;
      try {
        await this.updateGame(row.id);
      } catch (err) {
        this.log.warn(`Auto-update failed for game "${row.id}"`, {
          gameId: row.id,
          error: errorToMessage(err),
        });
      }
    }
  }

  async removeGame(gameId: string): Promise<void> {
    const row = this.db
      .select()
      .from(schema.installedGames)
      .where(eq(schema.installedGames.id, gameId))
      .get();

    if (!row) {
      throw new GamePluginError('game_not_found', `Game "${gameId}" is not installed`, 404);
    }

    const runtime = this.games.get(gameId);
    if (runtime) {
      for (const loaded of runtime.loadedVersions.values()) {
        this.safeDisposePlugin(gameId, loaded);
      }
      this.games.delete(gameId);
    }

    for (const [key, entry] of this.roomAffinities.entries()) {
      if (entry.gameId === gameId) {
        this.roomAffinities.delete(key);
      }
    }

    this.db.delete(schema.installedGames).where(eq(schema.installedGames.id, gameId)).run();

    const baseRoot = path.resolve(this.dataDir);
    const gameDir = path.resolve(baseRoot, row.id);
    if (!GAME_ID_PATTERN.test(row.id) || !gameDir.startsWith(baseRoot + path.sep)) {
      throw new GamePluginError('game_not_found', 'Invalid game directory', 400);
    }
    await fs.rm(gameDir, { recursive: true, force: true });
  }

  listInstalledGames(): InstalledGameInfo[] {
    const rows = this.db
      .select()
      .from(schema.installedGames)
      .orderBy(asc(schema.installedGames.installedAt))
      .all();
    return rows.map(toInstalledGameInfo);
  }

  getInstalledGame(gameId: string): InstalledGameInfo | null {
    const row = this.db
      .select()
      .from(schema.installedGames)
      .where(eq(schema.installedGames.id, gameId))
      .get();
    return row ? toInstalledGameInfo(row) : null;
  }

  updateGameSettings(
    gameId: string,
    patch: { autoUpdate?: boolean; enabledByDefault?: boolean },
  ): InstalledGameInfo {
    const row = this.db
      .select()
      .from(schema.installedGames)
      .where(eq(schema.installedGames.id, gameId))
      .get();

    if (!row) {
      throw new GamePluginError('game_not_found', `Game "${gameId}" is not installed`, 404);
    }

    const updates: Partial<typeof schema.installedGames.$inferInsert> = {
      updatedAt: Date.now(),
    };
    if (patch.autoUpdate !== undefined) {
      updates.autoUpdate = patch.autoUpdate ? 1 : 0;
    }
    if (patch.enabledByDefault !== undefined) {
      updates.enabledByDefault = patch.enabledByDefault ? 1 : 0;
    }

    this.db.update(schema.installedGames).set(updates).where(eq(schema.installedGames.id, gameId)).run();
    return this.requireInstalledGame(gameId);
  }

  listSpaceGames(spaceId: string): SpaceGameInfo[] {
    const games = this.db
      .select()
      .from(schema.installedGames)
      .orderBy(asc(schema.installedGames.installedAt))
      .all();

    const overrides = this.db
      .select()
      .from(schema.spaceEnabledGames)
      .where(eq(schema.spaceEnabledGames.spaceId, spaceId))
      .all();

    const overrideMap = new Map(overrides.map((o) => [o.gameId, o.enabled === 1]));
    return games.map((game) => {
      const enabled = overrideMap.get(game.id) ?? game.enabledByDefault === 1;
      return toSpaceGameInfo(game, enabled);
    });
  }

  setSpaceGameEnabled(spaceId: string, gameId: string, enabled: boolean): SpaceGameInfo {
    const game = this.db
      .select()
      .from(schema.installedGames)
      .where(eq(schema.installedGames.id, gameId))
      .get();

    if (!game) {
      throw new GamePluginError('game_not_found', `Game "${gameId}" is not installed`, 404);
    }

    const now = Date.now();
    this.db
      .insert(schema.spaceEnabledGames)
      .values({
        spaceId,
        gameId,
        enabled: enabled ? 1 : 0,
        updatedAt: now,
      })
      .onConflictDoUpdate({
        target: [schema.spaceEnabledGames.spaceId, schema.spaceEnabledGames.gameId],
        set: {
          enabled: enabled ? 1 : 0,
          updatedAt: now,
        },
      })
      .run();

    return toSpaceGameInfo(game, enabled);
  }

  isGameEnabledInSpace(spaceId: string, gameId: string): boolean {
    const game = this.db
      .select()
      .from(schema.installedGames)
      .where(eq(schema.installedGames.id, gameId))
      .get();

    if (!game || game.status !== 'installed') {
      return false;
    }

    const override = this.db
      .select()
      .from(schema.spaceEnabledGames)
      .where(
        and(eq(schema.spaceEnabledGames.spaceId, spaceId), eq(schema.spaceEnabledGames.gameId, gameId)),
      )
      .get();

    return override !== undefined ? override.enabled === 1 : game.enabledByDefault === 1;
  }

  listAvailableGamesForSpace(spaceId: string): AvailableGameInfo[] {
    return this.listSpaceGames(spaceId)
      .filter((game) => game.status === 'installed' && game.enabled)
      .map((game) => ({
        id: game.id,
        name: game.name,
        version: game.version,
        description: game.description,
        author: game.author,
        minPlayers: game.minPlayers,
        maxPlayers: game.maxPlayers,
        capabilities: game.capabilities,
        iconUrl: game.iconUrl,
        coverUrl: game.coverUrl,
      }));
  }

  async createRoom(
    channelId: string,
    gameId: string,
    userId: string,
    body: unknown,
    query: Record<string, string>,
  ): Promise<{ roomId: string; version: string; result: unknown }> {
    const runtime = this.games.get(gameId);
    if (!runtime) {
      throw new GamePluginError('game_not_found', `Game "${gameId}" is not loaded`, 404);
    }

    const spaceId = this.options.getChannelSpaceId(channelId);
    if (spaceId && !this.isGameEnabledInSpace(spaceId, gameId)) {
      throw new GamePluginError('game_disabled', `Game "${gameId}" is disabled in this space`, 403);
    }

    const loaded = runtime.loadedVersions.get(runtime.activeVersion);
    if (!loaded) {
      throw new GamePluginError('game_not_found', `Active version for "${gameId}" is not loaded`, 404);
    }

    const { roomId, result } = loaded.plugin.createRoom(channelId, userId, body, query);
    const key = roomAffinityKey(channelId, gameId, roomId);
    this.roomAffinities.set(key, {
      channelId,
      gameId,
      roomId,
      version: loaded.version,
    });

    return {
      roomId,
      version: loaded.version,
      result,
    };
  }

  readRoom(
    channelId: string,
    gameId: string,
    roomId: string,
    userId: string,
    query: Record<string, string>,
  ): unknown {
    const loaded = this.resolveRoomPlugin(channelId, gameId, roomId);
    return loaded.plugin.getState(roomId, channelId, userId, query);
  }

  commandRoom(
    channelId: string,
    gameId: string,
    roomId: string,
    userId: string,
    body: unknown,
    query: Record<string, string>,
  ): unknown {
    const loaded = this.resolveRoomPlugin(channelId, gameId, roomId);
    return loaded.plugin.handleCommand(roomId, channelId, userId, body, query);
  }

  listChannelRooms(channelId: string): GameRoomSummary[] {
    const summaries: GameRoomSummary[] = [];
    for (const runtime of this.games.values()) {
      for (const loaded of runtime.loadedVersions.values()) {
        try {
          const rooms = loaded.plugin.listRooms(channelId);
          for (const room of rooms) {
            summaries.push(room);
          }
        } catch (err) {
          this.log.error(`Plugin listRooms failed for "${runtime.gameId}" v${loaded.version}`, {
            gameId: runtime.gameId,
            version: loaded.version,
            channelId,
            error: errorToMessage(err),
          });
        }
      }
    }
    return summaries;
  }

  resolveAssetPath(gameId: string, version: string, relativePath: string): string | null {
    const loaded = this.games.get(gameId)?.loadedVersions.get(version);
    if (!loaded) return null;
    const webRoot = path.resolve(loaded.dir, 'web');
    return resolveContainedPath(webRoot, relativePath);
  }

  resolveIconPath(gameId: string): string | null {
    const runtime = this.games.get(gameId);
    if (!runtime) return null;
    const loaded = runtime.loadedVersions.get(runtime.activeVersion);
    if (!loaded || !loaded.iconEntry) return null;
    return resolveContainedPath(loaded.dir, loaded.iconEntry);
  }

  resolveCoverPath(gameId: string): string | null {
    const runtime = this.games.get(gameId);
    if (!runtime) return null;
    const loaded = runtime.loadedVersions.get(runtime.activeVersion);
    if (!loaded || !loaded.coverEntry) return null;
    return resolveContainedPath(loaded.dir, loaded.coverEntry);
  }

  tick(): void {
    for (const runtime of this.games.values()) {
      for (const loaded of runtime.loadedVersions.values()) {
        try {
          loaded.plugin.tick();
        } catch (err) {
          this.log.error(`Plugin tick failed for "${runtime.gameId}" v${loaded.version}`, {
            gameId: runtime.gameId,
            version: loaded.version,
            error: errorToMessage(err),
          });
        }
      }
      this.drainIdleVersionsForGame(runtime);
    }
  }

  async flushCleanups(): Promise<void> {
    if (this.pendingCleanups.size === 0) return;
    await Promise.allSettled([...this.pendingCleanups]);
  }

  dispose(): void {
    this.disposed = true;
    if (this.tickTimer) {
      clearInterval(this.tickTimer);
      this.tickTimer = null;
    }
    if (this.autoUpdateTimer) {
      clearInterval(this.autoUpdateTimer);
      this.autoUpdateTimer = null;
    }

    for (const runtime of this.games.values()) {
      for (const loaded of runtime.loadedVersions.values()) {
        this.safeDisposePlugin(runtime.gameId, loaded);
      }
    }
    this.games.clear();
    this.roomAffinities.clear();
  }

  private resolveRoomPlugin(channelId: string, gameId: string, roomId: string): LoadedPluginVersion {
    const affinity = this.roomAffinities.get(roomAffinityKey(channelId, gameId, roomId));
    if (!affinity) {
      throw new GamePluginError('game_room_not_found', `Room "${roomId}" not found`, 404);
    }
    const loaded = this.games.get(gameId)?.loadedVersions.get(affinity.version);
    if (!loaded) {
      this.roomAffinities.delete(roomAffinityKey(channelId, gameId, roomId));
      throw new GamePluginError('game_room_not_found', `Room "${roomId}" version is no longer loaded`, 404);
    }
    return loaded;
  }

  private drainIdleVersionsForGame(runtime: ManagedGameRuntime): void {
    for (const [version, loaded] of runtime.loadedVersions.entries()) {
      this.pruneClosedRoomsForVersion(runtime.gameId, loaded);

      if (version === runtime.activeVersion) continue;

      if (!this.versionHasActiveRooms(runtime.gameId, loaded)) {
        this.safeDisposePlugin(runtime.gameId, loaded);
        runtime.loadedVersions.delete(version);
        this.clearAffinitiesForVersion(runtime.gameId, version);
        this.scheduleDirRemoval(loaded.dir);
      }
    }
  }

  private pruneClosedRoomsForVersion(gameId: string, loaded: LoadedPluginVersion): void {
    const channels = new Set<string>();
    for (const entry of this.roomAffinities.values()) {
      if (entry.gameId === gameId && entry.version === loaded.version) {
        channels.add(entry.channelId);
      }
    }

    for (const channelId of channels) {
      let activeIds: Set<string>;
      try {
        activeIds = new Set(loaded.plugin.listRooms(channelId).map((room) => room.roomId));
      } catch {
        continue;
      }

      for (const [key, entry] of this.roomAffinities.entries()) {
        if (
          entry.gameId === gameId &&
          entry.version === loaded.version &&
          entry.channelId === channelId &&
          !activeIds.has(entry.roomId)
        ) {
          this.roomAffinities.delete(key);
        }
      }
    }
  }

  private versionHasActiveRooms(gameId: string, loaded: LoadedPluginVersion): boolean {
    if (typeof loaded.plugin.hasActiveRooms === 'function') {
      try {
        return loaded.plugin.hasActiveRooms();
      } catch (err) {
        this.log.warn(`Plugin hasActiveRooms failed for "${gameId}" v${loaded.version}`, {
          gameId,
          version: loaded.version,
          error: errorToMessage(err),
        });
      }
    }

    for (const entry of this.roomAffinities.values()) {
      if (entry.gameId === gameId && entry.version === loaded.version) {
        return true;
      }
    }
    return false;
  }

  private clearAffinitiesForVersion(gameId: string, version: string): void {
    for (const [key, entry] of this.roomAffinities.entries()) {
      if (entry.gameId === gameId && entry.version === version) {
        this.roomAffinities.delete(key);
      }
    }
  }

  private scheduleDirRemoval(dir: string): void {
    const promise = fs
      .rm(dir, { recursive: true, force: true })
      .catch((err: unknown) => {
        this.log.warn(`Failed to remove drained plugin directory "${dir}"`, {
          dir,
          error: errorToMessage(err),
        });
      })
      .finally(() => {
        this.pendingCleanups.delete(promise);
      });
    this.pendingCleanups.add(promise);
  }

  private safeDisposePlugin(gameId: string, loaded: LoadedPluginVersion): void {
    try {
      loaded.plugin.dispose();
    } catch (err) {
      this.log.warn(`Plugin dispose failed for "${gameId}" v${loaded.version}`, {
        gameId,
        version: loaded.version,
        error: errorToMessage(err),
      });
    }
  }

  private async seedDefaultGamesOnce(): Promise<void> {
    const defaults: Array<{
      id: string;
      fallbackName: string;
      seedBit: number;
      manifestUrl: string;
    }> = [
      {
        id: 'juno',
        fallbackName: 'Juno',
        seedBit: DEFAULT_GAME_SEED_BIT.juno,
        manifestUrl: this.options.defaultJunoManifestUrl.trim(),
      },
      {
        id: 'jolf',
        fallbackName: 'JOLF',
        seedBit: DEFAULT_GAME_SEED_BIT.jolf,
        manifestUrl: (this.options.defaultJolfManifestUrl ?? '').trim(),
      },
    ];

    const settings = this.db
      .select({ defaultGamesSeeded: schema.instanceSettings.defaultGamesSeeded })
      .from(schema.instanceSettings)
      .where(eq(schema.instanceSettings.id, 1))
      .get();

    let seededMask = settings?.defaultGamesSeeded ?? 0;
    let hasSettingsRow = Boolean(settings);

    for (const entry of defaults) {
      if (entry.manifestUrl.length === 0) continue;
      if ((seededMask & entry.seedBit) !== 0) continue;

      seededMask |= entry.seedBit;
      const now = Date.now();
      if (hasSettingsRow) {
        this.db
          .update(schema.instanceSettings)
          .set({ defaultGamesSeeded: seededMask, updatedAt: now })
          .where(eq(schema.instanceSettings.id, 1))
          .run();
      } else {
        this.db
          .insert(schema.instanceSettings)
          .values({ id: 1, defaultGamesSeeded: seededMask, updatedAt: now })
          .run();
        hasSettingsRow = true;
      }

      // If the instance admin already installed this game manually (same id or
      // same manifest URL), skip seeding so we never conflict with or overwrite
      // their existing installation.
      const existingById = this.db
        .select({ id: schema.installedGames.id, status: schema.installedGames.status })
        .from(schema.installedGames)
        .where(eq(schema.installedGames.id, entry.id))
        .get();
      if (existingById) {
        this.log.info(`Default game "${entry.id}" is already installed; skipping default seed`, {
          gameId: entry.id,
          status: existingById.status,
        });
        continue;
      }

      const existingByUrl = this.db
        .select({ id: schema.installedGames.id, status: schema.installedGames.status })
        .from(schema.installedGames)
        .where(eq(schema.installedGames.manifestUrl, entry.manifestUrl))
        .get();
      if (existingByUrl) {
        this.log.info(`Default game manifest for "${entry.id}" is already installed as "${existingByUrl.id}"; skipping default seed`, {
          gameId: existingByUrl.id,
          manifestUrl: entry.manifestUrl,
          status: existingByUrl.status,
        });
        continue;
      }

      try {
        await this.installFromManifest(entry.manifestUrl);
      } catch (err) {
        const message = errorToMessage(err);
        this.log.warn(`Failed to seed default ${entry.fallbackName} game plugin at boot; recording error status`, {
          gameId: entry.id,
          manifestUrl: entry.manifestUrl,
          error: message,
        });

        // Never overwrite an already-installed row (e.g. from a concurrent manual install).
        const currentById = this.db
          .select({ id: schema.installedGames.id, status: schema.installedGames.status })
          .from(schema.installedGames)
          .where(eq(schema.installedGames.id, entry.id))
          .get();
        if (currentById?.status === 'installed') {
          continue;
        }

        const existingForUrl = this.db
          .select({ id: schema.installedGames.id, status: schema.installedGames.status })
          .from(schema.installedGames)
          .where(eq(schema.installedGames.manifestUrl, entry.manifestUrl))
          .get();
        if (existingForUrl?.status === 'installed') {
          continue;
        }

        const fallbackId = existingForUrl?.id ?? entry.id;
        const ts = Date.now();
        this.db
          .insert(schema.installedGames)
          .values({
            id: fallbackId,
            manifestUrl: entry.manifestUrl,
            name: entry.fallbackName,
            version: '0.0.0',
            description: '',
            author: '',
            license: '',
            homepage: null,
            minPlayers: 2,
            maxPlayers: 6,
            iconPath: null,
            coverPath: null,
            capabilitiesJson: '{}',
            bundleSha256: '',
            autoUpdate: 1,
            enabledByDefault: 1,
            status: 'error',
            lastError: message,
            manifestEtag: null,
            installedAt: ts,
            updatedAt: ts,
            lastCheckedAt: ts,
          })
          .onConflictDoUpdate({
            target: schema.installedGames.id,
            set: {
              status: 'error',
              lastError: message,
              updatedAt: ts,
              lastCheckedAt: ts,
            },
          })
          .run();
      }
    }
  }

  private startTimers(): void {
    if (!this.tickTimer) {
      this.tickTimer = setInterval(() => {
        this.tick();
      }, TICK_INTERVAL_MS);
      this.tickTimer.unref();
    }

    if (!this.autoUpdateTimer && this.options.autoUpdateIntervalMs > 0) {
      this.autoUpdateTimer = setInterval(() => {
        void this.checkAutoUpdates();
      }, this.options.autoUpdateIntervalMs);
      this.autoUpdateTimer.unref();
    }
  }

  private buildHostContext(gameId: string, version: string): GameHostContext {
    return {
      gameId,
      version,
      getChannelSpaceId: (channelId) => this.options.getChannelSpaceId(channelId),
      isUserInVoice: (channelId, userId) => this.options.isUserInVoice(channelId, userId),
      notifyChannel: (channelId, roomId, roomListChanged) => {
        this.options.notifyChannel(channelId, gameId, roomId, roomListChanged);
      },
      getProfiles: (spaceId, userIds) => getSanitizedSpaceProfiles(spaceId, userIds, this.db),
      progression: {
        settleRound: (input) => settleGameRound(gameId, input, this.db),
        readRanking: (spaceId, viewerUserId, page) =>
          readGameRanking(gameId, spaceId, viewerUserId, page, this.db),
      },
      log: this.log,
    };
  }

  private async loadPluginVersion(
    gameId: string,
    version: string,
    versionDir: string,
    entries: EntryPathsSpec,
  ): Promise<LoadedPluginVersion> {
    const serverPath = resolveContainedPath(versionDir, entries.server);
    if (!serverPath) {
      throw new Error(`Invalid server entry path "${entries.server}"`);
    }

    const moduleUrl = `${pathToFileURL(serverPath).href}?v=${encodeURIComponent(version)}&t=${Date.now()}`;
    const imported: unknown = await import(moduleUrl);
    if (typeof imported !== 'object' || imported === null) {
      throw new Error(`Plugin "${gameId}" server module did not export an object`);
    }

    const factory = (imported as Record<string, unknown>).createGamePlugin;
    if (typeof factory !== 'function') {
      throw new Error(`Plugin "${gameId}" server module must export createGamePlugin(host)`);
    }

    const host = this.buildHostContext(gameId, version);
    const plugin = (factory as GamePluginFactory)(host);
    if (!isValidPluginInstance(plugin)) {
      throw new Error(`Plugin "${gameId}" createGamePlugin(host) returned an invalid plugin interface`);
    }

    return {
      version,
      dir: versionDir,
      serverEntry: entries.server,
      clientEntry: entries.client,
      iconEntry: entries.icon,
      coverEntry: entries.cover,
      plugin,
    };
  }

  private versionDir(gameId: string, version: string): string {
    return path.join(this.dataDir, gameId, version);
  }

  private async writeStoredManifest(versionDir: string, manifest: GameManifest): Promise<void> {
    const manifestPath = path.join(versionDir, STORED_MANIFEST_FILENAME);
    await fs.writeFile(manifestPath, JSON.stringify(manifest), 'utf8');
  }

  private async readStoredEntries(versionDir: string, row: InstalledGameRow): Promise<EntryPathsSpec> {
    const manifestPath = path.join(versionDir, STORED_MANIFEST_FILENAME);
    try {
      const raw = await fs.readFile(manifestPath, 'utf8');
      const validated = validateGameManifest(JSON.parse(raw));
      if (validated.ok) {
        return {
          server: validated.manifest.entry.server,
          client: validated.manifest.entry.client,
          icon: validated.manifest.entry.icon,
          cover: validated.manifest.entry.cover,
        };
      }
    } catch {
      // Fall back to conventional defaults if stored manifest file is absent.
    }

    return {
      server: 'server.mjs',
      client: 'web/index.html',
      icon: row.iconPath ?? null,
      cover: row.coverPath ?? null,
    };
  }

  private recordCheckError(gameId: string, message: string, checkedAt: number): void {
    this.db
      .update(schema.installedGames)
      .set({
        lastError: message,
        lastCheckedAt: checkedAt,
      })
      .where(eq(schema.installedGames.id, gameId))
      .run();
  }

  private requireInstalledGame(gameId: string): InstalledGameInfo {
    const info = this.getInstalledGame(gameId);
    if (!info) {
      throw new GamePluginError('game_not_found', `Game "${gameId}" is not installed`, 404);
    }
    return info;
  }
}
