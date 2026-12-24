import fs from 'node:fs/promises';
import path from 'node:path';
import { and, asc, eq } from 'drizzle-orm';
import {
  compareSemver,
  GAME_ID_PATTERN,
  GAME_PLUGIN_PERMISSIONS,
  LEGACY_GAME_PLUGIN_PERMISSIONS,
  gameManifestPermissions,
  gameRoomFeatures,
  validateGameManifest,
  type AvailableGameInfo,
  type ChannelGameRoom,
  type GameCapabilities,
  type GameInstallPreview,
  type GameManifest,
  type GamePluginPermission,
  type GameRoomFeatures,
  type InstalledGameInfo,
  type PendingGameUpdate,
  type SpaceGameInfo,
} from '@veyvox/shared/src/games.js';
import type { VoiceGame } from '@veyvox/shared';
import { getDb, schema, type DB } from '../db/index.js';
import { downloadAndExtractBundle, fetchGameManifest } from './bundleInstaller.js';
import { getSanitizedSpaceProfiles, readGameRanking, settleGameRound } from './gameProgression.js';
import { startPluginProcess } from './pluginProcess.js';
import { startInlinePlugin, type PluginRunner, type PluginStartSpec, type PluginStatus } from './pluginRunner.js';
import { GamePluginError, type GameHostContext, type GameHostLogger } from './pluginTypes.js';

const STORED_MANIFEST_FILENAME = '.veyvox-manifest.json';
const TICK_INTERVAL_MS = 1000;
/** How long a version without rooms keeps running before it is stopped. */
const IDLE_STOP_MS = 60_000;
const DEFAULT_MEMORY_MB = 128;
/** This many crashes inside the window put the game in the `error` status. */
const MAX_CRASHES = 3;
const CRASH_WINDOW_MS = 10 * 60_000;
/** Wait before a crashed version may start again: 1 s, then 4 s. */
const CRASH_BACKOFF_MS = 1000;

const WRONG_SIGNER = 'The manifest is not signed with the key this game was signed with before';

/** Totals since the server started, for metrics. */
export const gamePluginStats = { starts: 0, crashes: 0 };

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
  /** Called when a game stops being available without a request asking for it. */
  onGamesChanged?: () => void;
  /** A room is gone, whether the game closed it or its version stopped. */
  onRoomClosed?: (channelId: string, gameId: string, roomId: string) => void;
  /** Where plugin code runs. `inline` puts it back into this process, without any containment. */
  isolation?: 'process' | 'inline';
  /** Heap limit of a plugin process in MiB. */
  memoryMb?: number;
  callTimeoutMs?: number;
  idleStopMs?: number;
  log?: GameHostLogger;
  db?: DB;
}

/** A version present on disk. Its code only runs while `runner` is set. */
interface GameVersion {
  version: string;
  dir: string;
  entries: EntryPathsSpec;
  /** What its manifest asked for; never more than was approved. */
  permissions: GamePluginPermission[];
  runner: PluginRunner | null;
  starting: Promise<PluginRunner> | null;
  /** Room calls in progress; a busy version is never stopped as idle. */
  busy: number;
  ticking: boolean;
  idleSince: number | null;
  crashTimes: number[];
  retryAt: number;
  /** Set once the version was removed, so a late start is thrown away. */
  retired: boolean;
}

interface ManagedGameRuntime {
  gameId: string;
  activeVersion: string;
  previousVersion: string | null;
  versions: Map<string, GameVersion>;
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

function parseJson(raw: string | null): unknown {
  if (raw === null) return null;
  try {
    return JSON.parse(raw) as unknown;
  } catch {
    return null;
  }
}

function readPermissions(value: unknown): GamePluginPermission[] {
  return Array.isArray(value) ? GAME_PLUGIN_PERMISSIONS.filter((permission) => value.includes(permission)) : [];
}

/** Null marks a game installed before permissions existed: it had everything there was then. */
function approvedPermissions(row: InstalledGameRow): GamePluginPermission[] {
  return row.approvedPermissionsJson === null
    ? [...LEGACY_GAME_PLUGIN_PERMISSIONS]
    : readPermissions(parseJson(row.approvedPermissionsJson));
}

function pendingUpdate(row: InstalledGameRow): PendingGameUpdate | null {
  const stored = parseJson(row.pendingUpdateJson) as { version?: unknown; permissions?: unknown } | null;
  return typeof stored?.version === 'string'
    ? { version: stored.version, permissions: readPermissions(stored.permissions) }
    : null;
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
    disabled: row.disabled === 1,
    previousVersion: row.previousVersion,
    permissions: approvedPermissions(row),
    pendingUpdate: pendingUpdate(row),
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

function createGameVersion(
  version: string,
  dir: string,
  entries: EntryPathsSpec,
  permissions: GamePluginPermission[],
): GameVersion {
  return {
    version,
    dir,
    entries,
    permissions,
    runner: null,
    starting: null,
    busy: 0,
    ticking: false,
    idleSince: null,
    crashTimes: [],
    retryAt: 0,
    retired: false,
  };
}

/** The `installed_games` columns that come straight from a version's manifest. */
function manifestColumns(manifest: GameManifest) {
  return {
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
    approvedPermissionsJson: JSON.stringify(gameManifestPermissions(manifest)),
    pendingUpdateJson: null,
  };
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
  /** Tail of the running administrative operation per game. */
  private readonly gameLocks = new Map<string, Promise<unknown>>();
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

    const rows = this.db
      .select()
      .from(schema.installedGames)
      .orderBy(asc(schema.installedGames.installedAt))
      .all();

    for (const row of rows) {
      if (this.games.has(row.id)) continue;
      // Nothing is executed at boot: a version starts with its first room.
      const active = await this.findVersionOnDisk(row.id, row.version, row);
      if (active) {
        const previous = row.previousVersion
          ? await this.findVersionOnDisk(row.id, row.previousVersion, null)
          : null;
        const versions = new Map([[active.version, active]]);
        if (previous) versions.set(previous.version, previous);
        this.games.set(row.id, {
          gameId: row.id,
          activeVersion: active.version,
          previousVersion: previous?.version ?? null,
          versions,
        });
        if (row.previousVersion && !previous) this.updateRow(row.id, { previousVersion: null });
        await this.removeStrayVersions(row.id, new Set(versions.keys()));
      } else if (row.status === 'installed') {
        const message = `Game files for v${row.version} are missing`;
        this.log.error(`Failed to load installed game "${row.id}" v${row.version} at boot`, {
          gameId: row.id,
          version: row.version,
          error: message,
        });
        this.updateRow(row.id, { status: 'error', lastError: message, updatedAt: Date.now() });
      }
    }

    this.startTimers();
  }

  /** Reads a manifest for the admin to decide on. Downloads and runs nothing. */
  async previewInstall(manifestUrl: string): Promise<GameInstallPreview> {
    const { manifest, hash, signingKey } = await this.fetchForInstall(manifestUrl);
    this.assertInstallable(manifestUrl, manifest.id);
    return {
      id: manifest.id,
      name: manifest.name,
      version: manifest.version,
      description: manifest.description,
      author: manifest.author,
      permissions: gameManifestPermissions(manifest),
      signed: signingKey !== null,
      manifestHash: hash,
    };
  }

  /** With `manifestHash` only the manifest an admin was shown is installed. */
  async installFromManifest(manifestUrl: string, manifestHash?: string): Promise<InstalledGameInfo> {
    const { manifest, etag, hash, signingKey } = await this.fetchForInstall(manifestUrl);
    if (manifestHash !== undefined && manifestHash !== hash) {
      throw new GamePluginError('game_manifest_changed', 'Manifest changed since it was shown', 409);
    }
    return this.exclusive(manifest.id, () => this.installManifest(manifestUrl, manifest, etag, signingKey));
  }

  private async fetchForInstall(manifestUrl: string) {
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

    return fetched;
  }

  private async installManifest(
    manifestUrl: string,
    manifest: GameManifest,
    etag: string | null,
    signingKey: string | null,
  ): Promise<InstalledGameInfo> {
    const existingById = this.assertInstallable(manifestUrl, manifest.id);
    if (existingById?.signingKey && existingById.signingKey !== signingKey) {
      throw new GamePluginError('game_bundle_invalid', WRONG_SIGNER, 409);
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

    const loaded = createGameVersion(
      manifest.version,
      versionDir,
      manifest.entry,
      gameManifestPermissions(manifest),
    );
    try {
      await this.verifyVersion(manifest.id, loaded);
    } catch (err) {
      await fs.rm(versionDir, { recursive: true, force: true }).catch(() => {});
      throw new GamePluginError('game_bundle_invalid', errorToMessage(err), 400);
    }

    const now = Date.now();
    const columns = {
      ...manifestColumns(manifest),
      manifestUrl,
      status: 'installed' as const,
      lastError: null,
      manifestEtag: etag,
      previousVersion: null,
      signingKey,
      updatedAt: now,
      lastCheckedAt: now,
    };
    if (existingById) {
      await this.stopRuntime(manifest.id);
      this.updateRow(manifest.id, columns);
    } else {
      this.db
        .insert(schema.installedGames)
        .values({ id: manifest.id, ...columns, autoUpdate: 1, enabledByDefault: 1, installedAt: now })
        .run();
    }

    this.games.set(manifest.id, {
      gameId: manifest.id,
      activeVersion: manifest.version,
      previousVersion: null,
      versions: new Map([[manifest.version, loaded]]),
    });

    const saved = this.getInstalledGame(manifest.id);
    if (!saved) {
      throw new GamePluginError('game_not_found', `Game "${manifest.id}" disappeared after install`, 500);
    }
    return saved;
  }

  /** Refuses an id or URL that is taken; returns the row of a failed install to repair. */
  private assertInstallable(manifestUrl: string, gameId: string): InstalledGameRow | undefined {
    const existingById = this.db
      .select()
      .from(schema.installedGames)
      .where(eq(schema.installedGames.id, gameId))
      .get();
    if (existingById && (existingById.manifestUrl !== manifestUrl || existingById.status === 'installed')) {
      throw new GamePluginError('game_already_installed', `Game "${gameId}" is already installed`, 409);
    }

    const existingByUrl = this.db
      .select()
      .from(schema.installedGames)
      .where(eq(schema.installedGames.manifestUrl, manifestUrl))
      .get();
    if (existingByUrl && existingByUrl.id !== gameId) {
      throw new GamePluginError(
        'game_already_installed',
        `Manifest URL is already registered for game "${existingByUrl.id}"`,
        409,
      );
    }
    return existingById;
  }

  /**
   * Installs the newest version. One that asks for more permissions than the
   * game has is only recorded as `pendingUpdate`, until an admin passes them.
   */
  async updateGame(gameId: string, granted: GamePluginPermission[] = []): Promise<InstalledGameInfo> {
    return this.exclusive(gameId, () => this.updateGameNow(gameId, granted));
  }

  private async updateGameNow(gameId: string, granted: GamePluginPermission[]): Promise<InstalledGameInfo> {
    const row = this.requireRow(gameId);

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
        .set({ lastCheckedAt: now, pendingUpdateJson: null })
        .where(eq(schema.installedGames.id, gameId))
        .run();
      return this.requireInstalledGame(gameId);
    }

    const { manifest, etag, signingKey } = fetched;
    if (manifest.id !== gameId) {
      const message = `Manifest id "${manifest.id}" does not match installed game "${gameId}"`;
      this.recordCheckError(gameId, message, now);
      throw new GamePluginError('game_update_failed', message, 400);
    }

    const isRecoveringFromError = row.status !== 'installed' || !this.games.has(gameId);
    if (!isRecoveringFromError && compareSemver(manifest.version, row.version) <= 0) {
      this.db
        .update(schema.installedGames)
        .set({ lastCheckedAt: now, manifestEtag: etag, pendingUpdateJson: null })
        .where(eq(schema.installedGames.id, gameId))
        .run();
      return this.requireInstalledGame(gameId);
    }

    // The first signed version decides who may publish updates from then on.
    if (row.signingKey && row.signingKey !== signingKey) {
      this.recordCheckError(gameId, WRONG_SIGNER, now);
      throw new GamePluginError('game_update_failed', WRONG_SIGNER, 409);
    }

    const approved = approvedPermissions(row);
    const added = gameManifestPermissions(manifest).filter((permission) => !approved.includes(permission));
    if (added.some((permission) => !granted.includes(permission))) {
      // The ETag is not stored: the approval has to see this manifest again.
      const pending: PendingGameUpdate = { version: manifest.version, permissions: added };
      this.updateRow(gameId, { pendingUpdateJson: JSON.stringify(pending), lastCheckedAt: now });
      return this.requireInstalledGame(gameId);
    }

    // Busy while it is looked at, so a tick cannot remove it as unused meanwhile.
    const onDisk = this.games.get(gameId)?.versions.get(manifest.version);
    const prepare = () => this.prepareVersion(gameId, manifest, isRecoveringFromError ? null : (onDisk ?? null), now);
    const next = await (onDisk ? this.whileBusy(onDisk, prepare) : prepare());

    const updatedAt = Date.now();
    const runtime = this.games.get(gameId);
    // The version being replaced is what a rollback returns to, unless it was
    // already broken: then the last good one stays.
    const candidate = row.status === 'installed' && row.version !== manifest.version ? row.version : row.previousVersion;
    const previousVersion =
      candidate && candidate !== manifest.version && runtime?.versions.has(candidate) ? candidate : null;

    this.updateRow(gameId, {
      ...manifestColumns(manifest),
      status: 'installed',
      lastError: null,
      manifestEtag: etag,
      signingKey,
      previousVersion,
      updatedAt,
      lastCheckedAt: updatedAt,
    });

    if (!runtime) {
      this.games.set(gameId, {
        gameId,
        activeVersion: manifest.version,
        previousVersion: null,
        versions: new Map([[manifest.version, next]]),
      });
    } else {
      const replaced = runtime.versions.get(manifest.version);
      runtime.versions.set(manifest.version, next);
      runtime.activeVersion = manifest.version;
      runtime.previousVersion = previousVersion;
      if (replaced && replaced !== next) await this.stopVersion(gameId, replaced, true);
      await this.refreshRuntime(runtime, false);
    }

    return this.requireInstalledGame(gameId);
  }

  /** Downloads and tries out a version, unless the very same one is still on disk. */
  private async prepareVersion(
    gameId: string,
    manifest: GameManifest,
    onDisk: GameVersion | null,
    checkedAt: number,
  ): Promise<GameVersion> {
    // Left by a rollback with rooms still open: replacing its files would only end those rooms.
    const stored = onDisk ? await this.readStoredManifest(onDisk.dir) : null;
    if (onDisk && stored?.bundle.sha256 === manifest.bundle.sha256) return onDisk;

    await this.flushCleanups();
    const dir = this.versionDir(gameId, manifest.version);
    try {
      await downloadAndExtractBundle(manifest, dir, {
        allowLoopbackDev: this.allowLoopbackDev,
      });
    } catch (err) {
      const message = errorToMessage(err);
      this.recordCheckError(gameId, message, checkedAt);
      throw new GamePluginError('game_update_failed', message, 502);
    }

    await this.writeStoredManifest(dir, manifest);

    const next = createGameVersion(manifest.version, dir, manifest.entry, gameManifestPermissions(manifest));
    try {
      await this.verifyVersion(gameId, next);
    } catch (err) {
      await fs.rm(dir, { recursive: true, force: true }).catch(() => {});
      const message = errorToMessage(err);
      this.recordCheckError(gameId, message, checkedAt);
      throw new GamePluginError('game_update_failed', message, 500);
    }
    return next;
  }

  /**
   * Goes back to the version that ran before the last update. Rooms open on the
   * version left behind finish there, as after an update. Auto-update is turned
   * off, or the next check would install the same version again.
   */
  async rollbackGame(gameId: string): Promise<InstalledGameInfo> {
    return this.exclusive(gameId, async () => {
      const row = this.requireRow(gameId);
      const runtime = this.games.get(gameId);
      const target = row.previousVersion ? runtime?.versions.get(row.previousVersion) : undefined;
      const manifest = target ? await this.readStoredManifest(target.dir) : null;
      if (!runtime || !target || !manifest) {
        throw new GamePluginError('game_update_failed', `Game "${gameId}" has no version to return to`, 409);
      }

      this.updateRow(gameId, {
        ...manifestColumns(manifest),
        status: 'installed',
        lastError: null,
        // Forget the ETag: a later manual update must see the manifest again.
        manifestEtag: null,
        autoUpdate: 0,
        previousVersion: null,
        updatedAt: Date.now(),
      });
      target.crashTimes = [];
      target.retryAt = 0;
      runtime.activeVersion = target.version;
      runtime.previousVersion = null;
      await this.refreshRuntime(runtime, false);
      return this.requireInstalledGame(gameId);
    });
  }

  async checkAutoUpdates(): Promise<void> {
    const autoUpdateRows = this.db
      .select({ id: schema.installedGames.id })
      .from(schema.installedGames)
      .where(and(eq(schema.installedGames.autoUpdate, 1), eq(schema.installedGames.disabled, 0)))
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
    return this.exclusive(gameId, () => this.removeGameNow(gameId));
  }

  private async removeGameNow(gameId: string): Promise<void> {
    const row = this.requireRow(gameId);
    await this.stopRuntime(gameId);

    this.db.delete(schema.installedGames).where(eq(schema.installedGames.id, gameId)).run();

    const baseRoot = path.resolve(this.dataDir);
    const gameDir = path.resolve(baseRoot, row.id);
    if (!GAME_ID_PATTERN.test(row.id) || !gameDir.startsWith(baseRoot + path.sep)) {
      throw new GamePluginError('game_not_found', 'Invalid game directory', 400);
    }
    // Windows can hold a file for a moment after the game's process ended.
    await fs.rm(gameDir, { recursive: true, force: true, maxRetries: 5, retryDelay: 100 });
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

  async updateGameSettings(
    gameId: string,
    patch: { autoUpdate?: boolean; enabledByDefault?: boolean; disabled?: boolean },
  ): Promise<InstalledGameInfo> {
    const row = this.requireRow(gameId);
    const updates: Partial<typeof schema.installedGames.$inferInsert> = {
      updatedAt: Date.now(),
    };
    if (patch.autoUpdate !== undefined) {
      updates.autoUpdate = patch.autoUpdate ? 1 : 0;
    }
    if (patch.enabledByDefault !== undefined) {
      updates.enabledByDefault = patch.enabledByDefault ? 1 : 0;
    }
    if (patch.disabled !== undefined) {
      updates.disabled = patch.disabled ? 1 : 0;
    }

    const runtime = this.games.get(gameId);
    if (patch.disabled === false && row.disabled === 1 && row.status === 'error' && runtime) {
      // Turning a game off and on again is how an admin retries one that kept crashing.
      updates.status = 'installed';
      updates.lastError = null;
      for (const version of runtime.versions.values()) {
        version.crashTimes = [];
        version.retryAt = 0;
      }
    }
    // Written first: from here on no new room can start.
    this.updateRow(gameId, updates);

    if (patch.disabled === true && runtime) {
      await Promise.all([...runtime.versions.values()].map((version) => this.stopVersion(gameId, version, false)));
      await this.refreshRuntime(runtime, false);
    }
    return this.requireInstalledGame(gameId);
  }

  listSpaceGames(spaceId: string): SpaceGameInfo[] {
    // A game turned off for the instance is not a choice a space has.
    const games = this.db
      .select()
      .from(schema.installedGames)
      .where(eq(schema.installedGames.disabled, 0))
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

    if (!game || game.status !== 'installed' || game.disabled === 1) {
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
  ): Promise<{ roomId: string; version: string; features: GameRoomFeatures; result: unknown }> {
    const runtime = this.games.get(gameId);
    if (!runtime) {
      throw new GamePluginError('game_not_found', `Game "${gameId}" is not loaded`, 404);
    }

    const row = this.requireRow(gameId);
    const spaceId = this.options.getChannelSpaceId(channelId);
    if (
      row.disabled === 1 ||
      row.status !== 'installed' ||
      (spaceId && !this.isGameEnabledInSpace(spaceId, gameId))
    ) {
      throw new GamePluginError('game_disabled', `Game "${gameId}" is disabled in this space`, 403);
    }

    const active = runtime.versions.get(runtime.activeVersion);
    if (!active) {
      throw new GamePluginError('game_not_found', `Active version for "${gameId}" is not loaded`, 404);
    }

    return this.whileBusy(active, async () => {
      const runner = await this.ensureRunner(gameId, active);
      const { roomId, result } = await runner.createRoom(channelId, userId, body, query);
      if (active.runner !== runner) {
        throw new GamePluginError('game_crashed', `Game "${gameId}" stopped while creating a room`, 503);
      }
      this.roomAffinities.set(roomAffinityKey(channelId, gameId, roomId), {
        channelId,
        gameId,
        roomId,
        version: active.version,
      });
      return { roomId, version: active.version, features: gameRoomFeatures(active.permissions), result };
    });
  }

  async readRoom(
    channelId: string,
    gameId: string,
    roomId: string,
    userId: string,
    query: Record<string, string>,
  ): Promise<unknown> {
    const { version, runner } = this.resolveRoomRunner(channelId, gameId, roomId);
    return this.whileBusy(version, () => runner.getState(roomId, channelId, userId, query));
  }

  async commandRoom(
    channelId: string,
    gameId: string,
    roomId: string,
    userId: string,
    body: unknown,
    query: Record<string, string>,
  ): Promise<unknown> {
    const { version, runner } = this.resolveRoomRunner(channelId, gameId, roomId);
    return this.whileBusy(version, () => runner.handleCommand(roomId, channelId, userId, body, query));
  }

  /** The open room with its game's display name, or null when it is not (or no longer) there. */
  findRoom(channelId: string, gameId: string, roomId: string): VoiceGame | null {
    if (!this.roomAffinities.has(roomAffinityKey(channelId, gameId, roomId))) return null;
    const game = this.getInstalledGame(gameId);
    return game ? { gameId, roomId, name: game.name } : null;
  }

  async listChannelRooms(channelId: string): Promise<ChannelGameRoom[]> {
    const pending: Promise<ChannelGameRoom[]>[] = [];
    for (const runtime of this.games.values()) {
      for (const version of runtime.versions.values()) {
        // A version that is not running has no rooms.
        if (!version.runner) continue;
        // A room keeps the permissions of the version it was created on.
        const features = gameRoomFeatures(version.permissions);
        pending.push(
          version.runner.listRooms(channelId).then((rooms) => rooms.map((room) => ({ ...room, features })), (err: unknown) => {
            this.log.error(`Plugin listRooms failed for "${runtime.gameId}" v${version.version}`, {
              gameId: runtime.gameId,
              version: version.version,
              channelId,
              error: errorToMessage(err),
            });
            return [];
          }),
        );
      }
    }
    return (await Promise.all(pending)).flat();
  }

  resolveAssetPath(gameId: string, version: string, relativePath: string): string | null {
    const loaded = this.games.get(gameId)?.versions.get(version);
    if (!loaded) return null;
    const webRoot = path.resolve(loaded.dir, 'web');
    return resolveContainedPath(webRoot, relativePath);
  }

  resolveIconPath(gameId: string): string | null {
    const runtime = this.games.get(gameId);
    if (!runtime) return null;
    const loaded = runtime.versions.get(runtime.activeVersion);
    if (!loaded || !loaded.entries.icon) return null;
    return resolveContainedPath(loaded.dir, loaded.entries.icon);
  }

  resolveCoverPath(gameId: string): string | null {
    const runtime = this.games.get(gameId);
    if (!runtime) return null;
    const loaded = runtime.versions.get(runtime.activeVersion);
    if (!loaded || !loaded.entries.cover) return null;
    return resolveContainedPath(loaded.dir, loaded.entries.cover);
  }

  /** One second of game time for every running version. Resolves when all answered. */
  async tick(): Promise<void> {
    await Promise.all([...this.games.values()].map((runtime) => this.refreshRuntime(runtime, true)));
  }

  async flushCleanups(): Promise<void> {
    if (this.pendingCleanups.size === 0) return;
    await Promise.allSettled([...this.pendingCleanups]);
  }

  /** Stops every plugin. Resolves once none is running any more. */
  async dispose(): Promise<void> {
    this.disposed = true;
    if (this.tickTimer) {
      clearInterval(this.tickTimer);
      this.tickTimer = null;
    }
    if (this.autoUpdateTimer) {
      clearInterval(this.autoUpdateTimer);
      this.autoUpdateTimer = null;
    }

    const versions = [...this.games.values()].flatMap((runtime) => [...runtime.versions.values()]);
    this.games.clear();
    this.roomAffinities.clear();
    await Promise.all(
      versions.map(async (version) => {
        version.retired = true;
        const runner = version.runner;
        version.runner = null;
        // One that is still starting is thrown away by ensureRunner() once it is up.
        await runner?.dispose();
      }),
    );
  }

  /** Every way a single room ends goes through here, so nobody stays shown in it. */
  private forgetRoom(key: string, entry: RoomAffinityEntry): void {
    if (this.roomAffinities.delete(key)) {
      this.options.onRoomClosed?.(entry.channelId, entry.gameId, entry.roomId);
    }
  }

  private resolveRoomRunner(
    channelId: string,
    gameId: string,
    roomId: string,
  ): { version: GameVersion; runner: PluginRunner } {
    const key = roomAffinityKey(channelId, gameId, roomId);
    const affinity = this.roomAffinities.get(key);
    if (!affinity) {
      throw new GamePluginError('game_room_not_found', `Room "${roomId}" not found`, 404);
    }
    const version = this.games.get(gameId)?.versions.get(affinity.version);
    if (!version?.runner) {
      this.forgetRoom(key, affinity);
      throw new GamePluginError('game_room_not_found', `Room "${roomId}" version is no longer loaded`, 404);
    }
    return { version, runner: version.runner };
  }

  private async whileBusy<T>(version: GameVersion, work: () => Promise<T>): Promise<T> {
    version.busy += 1;
    try {
      return await work();
    } finally {
      version.busy -= 1;
    }
  }

  /** Runs one administrative operation per game at a time. */
  private async exclusive<T>(gameId: string, work: () => Promise<T>): Promise<T> {
    const before = this.gameLocks.get(gameId) ?? Promise.resolve();
    const run = before.catch(() => {}).then(work);
    this.gameLocks.set(gameId, run);
    try {
      return await run;
    } finally {
      if (this.gameLocks.get(gameId) === run) this.gameLocks.delete(gameId);
    }
  }

  // ─── Running versions ─────────────────────────────────────────────────────

  private startRunner(gameId: string, version: GameVersion): Promise<PluginRunner> {
    const serverPath = resolveContainedPath(version.dir, version.entries.server);
    if (!serverPath) {
      return Promise.reject(new Error(`Invalid server entry path "${version.entries.server}"`));
    }
    gamePluginStats.starts += 1;
    const spec: PluginStartSpec = {
      gameId,
      version: version.version,
      dir: version.dir,
      serverPath,
      host: this.buildHostContext(gameId, version),
      onExit: (reason) => {
        this.handleCrash(gameId, version, reason);
      },
    };
    if (this.options.isolation === 'inline') return startInlinePlugin(spec);
    return startPluginProcess(spec, {
      memoryMb: this.options.memoryMb ?? DEFAULT_MEMORY_MB,
      callTimeoutMs: this.options.callTimeoutMs,
    });
  }

  /** Starts a new version once so a broken bundle is refused before it is activated. */
  private async verifyVersion(gameId: string, version: GameVersion): Promise<void> {
    const runner = await this.startRunner(gameId, version);
    if (runner.stopWhenIdle) {
      await runner.dispose();
    } else {
      version.runner = runner;
    }
  }

  private async ensureRunner(gameId: string, version: GameVersion): Promise<PluginRunner> {
    if (version.runner) return version.runner;
    if (!version.starting) {
      if (Date.now() < version.retryAt) {
        throw new GamePluginError('game_crashed', `Game "${gameId}" is waiting to restart`, 503);
      }
      version.starting = this.startRunner(gameId, version).then(
        async (runner) => {
          version.starting = null;
          if (version.retired) {
            await runner.dispose();
            throw new GamePluginError('game_crashed', `Game "${gameId}" was stopped while starting`, 503);
          }
          version.runner = runner;
          version.idleSince = null;
          return runner;
        },
        (err: unknown) => {
          version.starting = null;
          this.handleCrash(gameId, version, errorToMessage(err));
          throw new GamePluginError('game_crashed', errorToMessage(err), 503);
        },
      );
    }
    return version.starting;
  }

  /** A version stopped by itself: its rooms are gone and it may not come back at once. */
  private handleCrash(gameId: string, version: GameVersion, reason: string): void {
    version.runner = null;
    if (version.retired || this.disposed) return;

    gamePluginStats.crashes += 1;
    const now = Date.now();
    version.crashTimes = [...version.crashTimes.filter((time) => now - time < CRASH_WINDOW_MS), now];
    version.retryAt = now + CRASH_BACKOFF_MS * 4 ** (version.crashTimes.length - 1);
    this.log.error(`Game plugin "${gameId}" v${version.version} crashed`, {
      gameId,
      version: version.version,
      error: reason,
    });
    this.dropRooms(gameId, version.version);

    const runtime = this.games.get(gameId);
    if (version.crashTimes.length >= MAX_CRASHES && runtime?.versions.get(runtime.activeVersion) === version) {
      this.updateRow(gameId, {
        status: 'error',
        lastError: `Stopped after ${MAX_CRASHES} crashes in ${CRASH_WINDOW_MS / 60_000} minutes: ${reason}`,
        updatedAt: now,
      });
      this.options.onGamesChanged?.();
    }
  }

  /** Forgets a version's rooms and tells their channels, so clients leave them. */
  private dropRooms(gameId: string, version: string): void {
    for (const [key, entry] of this.roomAffinities.entries()) {
      if (entry.gameId !== gameId || entry.version !== version) continue;
      this.forgetRoom(key, entry);
      this.options.notifyChannel(entry.channelId, gameId, entry.roomId, true);
    }
  }

  private async stopVersion(gameId: string, version: GameVersion, retire: boolean): Promise<void> {
    if (retire) version.retired = true;
    if (version.starting) await version.starting.catch(() => {});
    const runner = version.runner;
    version.runner = null;
    version.idleSince = null;
    this.dropRooms(gameId, version.version);
    await runner?.dispose();
  }

  private async stopRuntime(gameId: string): Promise<void> {
    const runtime = this.games.get(gameId);
    if (!runtime) return;
    this.games.delete(gameId);
    await Promise.all([...runtime.versions.values()].map((version) => this.stopVersion(gameId, version, true)));
  }

  /** Asks every version for its rooms, then stops and removes the ones nobody needs. */
  private async refreshRuntime(runtime: ManagedGameRuntime, runTick: boolean): Promise<void> {
    await Promise.all(
      [...runtime.versions.values()].map((version) => this.refreshVersion(runtime, version, runTick)),
    );
  }

  private async refreshVersion(runtime: ManagedGameRuntime, version: GameVersion, runTick: boolean): Promise<void> {
    // A slow plugin gets its next tick after it answered this one, never two at once.
    if (runTick && version.ticking) return;

    const { runner } = version;
    let inUse = version.busy > 0 || version.starting !== null;
    if (runner) {
      // Rooms created while the question is on its way are not in the answer.
      const asked = this.roomsOfVersion(runtime.gameId, version.version);
      let status: PluginStatus;
      if (runTick) version.ticking = true;
      try {
        status = await runner.status([...new Set(asked.map(([, entry]) => entry.channelId))], runTick);
      } catch {
        return; // It stopped; handleCrash() took care of it.
      } finally {
        if (runTick) version.ticking = false;
      }
      if (version.runner !== runner) return;
      if (status.tickError !== undefined) {
        this.log.error(`Plugin tick failed for "${runtime.gameId}" v${version.version}`, {
          gameId: runtime.gameId,
          version: version.version,
          error: status.tickError,
        });
      }
      for (const [key, entry] of asked) {
        const open = status.rooms[entry.channelId];
        if (open && !open.includes(entry.roomId)) this.forgetRoom(key, entry);
      }
      const tracked = this.roomsOfVersion(runtime.gameId, version.version).length > 0;
      const isActiveVersion = version.version === runtime.activeVersion;
      inUse =
        version.busy > 0 ||
        // An old version follows its own answer; the active one stays up while either says so.
        (status.active === null ? tracked : status.active || (isActiveVersion && tracked));
    }

    if (inUse) {
      version.idleSince = null;
      return;
    }
    if (version.version === runtime.activeVersion) {
      if (!version.runner?.stopWhenIdle) return;
      version.idleSince ??= Date.now();
      if (Date.now() - version.idleSince < (this.options.idleStopMs ?? IDLE_STOP_MS)) return;
      await this.stopVersion(runtime.gameId, version, false);
      return;
    }
    if (version.version === runtime.previousVersion) {
      // Kept on disk for a rollback, but there is no reason to keep it running.
      if (version.runner) await this.stopVersion(runtime.gameId, version, false);
      return;
    }
    if (runtime.versions.get(version.version) !== version) return;
    runtime.versions.delete(version.version);
    await this.stopVersion(runtime.gameId, version, true);
    this.scheduleDirRemoval(version.dir);
  }

  private roomsOfVersion(gameId: string, version: string): [string, RoomAffinityEntry][] {
    return [...this.roomAffinities.entries()].filter(
      ([, entry]) => entry.gameId === gameId && entry.version === version,
    );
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
        void this.tick();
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

  /** Checked here, on the server's side, whatever process the plugin runs in. */
  private buildHostContext(gameId: string, { version, permissions }: GameVersion): GameHostContext {
    const need = (permission: GamePluginPermission): void => {
      if (permissions.includes(permission)) return;
      this.log.warn(`Game plugin "${gameId}" v${version} used an undeclared permission`, {
        gameId,
        version,
        permission,
      });
      throw new Error(`The manifest does not ask for the permission "${permission}"`);
    };
    return {
      gameId,
      version,
      getChannelSpaceId: (channelId) => this.options.getChannelSpaceId(channelId),
      isUserInVoice: (channelId, userId) => {
        need('voice.presence');
        return this.options.isUserInVoice(channelId, userId);
      },
      notifyChannel: (channelId, roomId, roomListChanged) => {
        this.options.notifyChannel(channelId, gameId, roomId, roomListChanged);
      },
      getProfiles: (spaceId, userIds) => {
        need('profiles.read');
        return getSanitizedSpaceProfiles(spaceId, userIds, this.db);
      },
      progression: {
        settleRound: (input) => {
          need('ranking.write');
          return settleGameRound(gameId, input, this.db);
        },
        readRanking: (spaceId, viewerUserId, page) => {
          need('ranking.read');
          return readGameRanking(gameId, spaceId, viewerUserId, page, this.db);
        },
      },
      log: this.log,
    };
  }

  private versionDir(gameId: string, version: string): string {
    return path.join(this.dataDir, gameId, version);
  }

  private async writeStoredManifest(versionDir: string, manifest: GameManifest): Promise<void> {
    const manifestPath = path.join(versionDir, STORED_MANIFEST_FILENAME);
    await fs.writeFile(manifestPath, JSON.stringify(manifest), 'utf8');
  }

  private async readStoredManifest(versionDir: string): Promise<GameManifest | null> {
    try {
      const raw = await fs.readFile(path.join(versionDir, STORED_MANIFEST_FILENAME), 'utf8');
      const validated = validateGameManifest(JSON.parse(raw));
      return validated.ok ? validated.manifest : null;
    } catch {
      return null;
    }
  }

  /**
   * A version extracted earlier, or null when its server entry is gone. `row`
   * gives the conventional entry paths of an install without a stored manifest.
   */
  private async findVersionOnDisk(
    gameId: string,
    version: string,
    row: InstalledGameRow | null,
  ): Promise<GameVersion | null> {
    const dir = this.versionDir(gameId, version);
    const manifest = await this.readStoredManifest(dir);
    const entries: EntryPathsSpec | null =
      manifest?.entry ??
      (row && { server: 'server.mjs', client: 'web/index.html', icon: row.iconPath, cover: row.coverPath });
    const serverPath = entries && resolveContainedPath(dir, entries.server);
    if (!entries || !serverPath) return null;
    try {
      if (!(await fs.stat(serverPath)).isFile()) return null;
    } catch {
      return null;
    }
    return createGameVersion(
      version,
      dir,
      entries,
      manifest ? gameManifestPermissions(manifest) : [...LEGACY_GAME_PLUGIN_PERMISSIONS],
    );
  }

  /** Versions that were still finishing rooms, or half downloaded, when the server stopped. */
  private async removeStrayVersions(gameId: string, keep: Set<string>): Promise<void> {
    const gameDir = path.join(this.dataDir, gameId);
    const entries = await fs.readdir(gameDir, { withFileTypes: true }).catch(() => []);
    for (const entry of entries) {
      if (entry.isDirectory() && !keep.has(entry.name)) this.scheduleDirRemoval(path.join(gameDir, entry.name));
    }
  }

  private recordCheckError(gameId: string, message: string, checkedAt: number): void {
    this.updateRow(gameId, { lastError: message, lastCheckedAt: checkedAt });
  }

  private updateRow(gameId: string, values: Partial<typeof schema.installedGames.$inferInsert>): void {
    this.db.update(schema.installedGames).set(values).where(eq(schema.installedGames.id, gameId)).run();
  }

  private requireRow(gameId: string): InstalledGameRow {
    const row = this.db
      .select()
      .from(schema.installedGames)
      .where(eq(schema.installedGames.id, gameId))
      .get();
    if (!row) {
      throw new GamePluginError('game_not_found', `Game "${gameId}" is not installed`, 404);
    }
    return row;
  }

  private requireInstalledGame(gameId: string): InstalledGameInfo {
    const info = this.getInstalledGame(gameId);
    if (!info) {
      throw new GamePluginError('game_not_found', `Game "${gameId}" is not installed`, 404);
    }
    return info;
  }
}
