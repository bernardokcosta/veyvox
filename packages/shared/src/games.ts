import type {
  GameCapabilities,
  GameManifest,
  GameManifestSignature,
  GamePluginPermission,
  GameRoomSummary,
} from './gamePluginApi.js';
import type { User } from './types.js';

export type * from './gamePluginApi.js';

/** Versions of the plugin host API this server offers. */
export const GAME_PLUGIN_API_VERSIONS: readonly number[] = [1];
export const GAME_PLUGIN_PERMISSIONS: readonly GamePluginPermission[] = [
  'voice.presence',
  'profiles.read',
  'ranking.read',
  'ranking.write',
  'realtime.data',
];
/**
 * What a game that declares no permissions stands for. Frozen: a permission
 * added later must be asked for, or old games would get it unapproved.
 */
export const LEGACY_GAME_PLUGIN_PERMISSIONS: readonly GamePluginPermission[] = [
  'voice.presence',
  'profiles.read',
  'ranking.read',
  'ranking.write',
];

export const GAME_ID_PATTERN = /^[a-z0-9][a-z0-9-]{1,31}$/;
export const GAME_BRIDGE_PROTOCOL_VERSION = 1 as const;
export const GAME_MAX_BUNDLE_BYTES = 104_857_600;

/** Limits of the real-time channel, for each client in each direction. */
export const GAME_REALTIME_MAX_FAST_BYTES = 1200;
export const GAME_REALTIME_MAX_RELIABLE_BYTES = 14 * 1024;
export const GAME_REALTIME_MAX_MESSAGES_PER_SECOND = 200;
export const GAME_REALTIME_MAX_BYTES_PER_SECOND = 256 * 1024;

const SHA256_HEX_PATTERN = /^[a-f0-9]{64}$/i;
const SEMVER_PATTERN =
  /^(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)(?:-((?:0|[1-9]\d*|\d*[a-zA-Z-][0-9a-zA-Z-]*)(?:\.(?:0|[1-9]\d*|\d*[a-zA-Z-][0-9a-zA-Z-]*))*))?(?:\+([0-9a-zA-Z-]+(?:\.[0-9a-zA-Z-]+)*))?$/;

export type InstalledGameStatus = 'installed' | 'installing' | 'error';

export interface InstalledGameInfo {
  id: string;
  manifestUrl: string;
  name: string;
  version: string;
  description: string;
  author: string;
  license: string;
  homepage: string | null;
  minPlayers: number;
  maxPlayers: number;
  capabilities: GameCapabilities;
  autoUpdate: boolean;
  enabledByDefault: boolean;
  status: InstalledGameStatus;
  lastError: string | null;
  installedAt: string;
  updatedAt: string;
  lastCheckedAt: string | null;
  hasIcon: boolean;
  hasCover: boolean;
  /** Turned off for the whole instance; spaces do not see it. */
  disabled: boolean;
  /** Version a rollback returns to, if one is kept. */
  previousVersion: string | null;
  /** What the game was allowed to use. */
  permissions: GamePluginPermission[];
  /** An update that asks for more than that and waits for an admin. */
  pendingUpdate: PendingGameUpdate | null;
}

export interface PendingGameUpdate {
  version: string;
  /** Only the permissions that were not granted yet. */
  permissions: GamePluginPermission[];
}

/** What an admin sees before confirming an installation. */
export interface GameInstallPreview {
  id: string;
  name: string;
  version: string;
  description: string;
  author: string;
  permissions: GamePluginPermission[];
  /** The publisher signed it; later updates must be signed with the same key. */
  signed: boolean;
  /** Sent back with the installation, so nothing else than what was shown gets installed. */
  manifestHash: string;
}

export interface SpaceGameInfo {
  id: string;
  name: string;
  version: string;
  description: string;
  author: string;
  minPlayers: number;
  maxPlayers: number;
  capabilities: GameCapabilities;
  enabled: boolean;
  enabledByDefault: boolean;
  status: InstalledGameStatus;
  iconUrl: string;
  coverUrl: string;
}

export interface AvailableGameInfo {
  id: string;
  name: string;
  version: string;
  description: string;
  author: string;
  minPlayers: number;
  maxPlayers: number;
  capabilities: GameCapabilities;
  iconUrl: string;
  coverUrl: string;
}

/** What the permissions of a room's version unlock in the web client. */
export interface GameRoomFeatures {
  realtime?: 1;
}

/** A room as the server lists it: the plugin's own summary plus what the host knows. */
export interface ChannelGameRoom extends GameRoomSummary {
  features?: GameRoomFeatures;
}

/** Host abilities a game may look for. A missing one means an older Veyvox. */
export interface GameHostFeatures extends GameRoomFeatures {
  visibility: 1;
  keyEvents: 1;
  presentation: 1;
  registeredSfx: 1;
  /** `host:focus_changed` and `host:init` say why the game is not focused. */
  focusReason: 1;
  /** `host:realtime_state` carries `rttMs` and `lossPercent`. Only with `realtime`. */
  realtimeStats?: 1;
  /** `host:realtime_peers` says who is reached directly. Only with `realtime`. */
  realtimeDirect?: 1;
}

export type GameRealtimeChannelKind = 'fast' | 'reliable';

export interface GameRealtimePeer {
  userId: string;
  displayName: string;
  avatarUrl: string | null;
  /** False while a peer who dropped still has time to come back. */
  connected: boolean;
  /** `fast` goes from browser to browser, not through the call's server. Absent when it does not. */
  direct?: boolean;
}

export type GameRealtimeErrorCode = 'too_large' | 'rate_limited' | 'not_peer' | 'not_permitted' | 'closed';

export type GameVisibilityReason =
  /** On screen. */
  | 'shown'
  /** The player went back to the call; the game keeps running. */
  | 'minimized'
  /** Another page of the app is on screen. */
  | 'navigated'
  /** The browser tab or the window is hidden. */
  | 'page_hidden';

/** What stands between the game and the player's input. The first that applies, in this order. */
export type GameFocusReason =
  /** Not on screen; `host:visibility_changed` says more. */
  | 'hidden'
  /** Another window is in front. */
  | 'window'
  /** A dialog or panel of Veyvox is over it. */
  | 'covered'
  /** The call is coming back by itself. */
  | 'reconnecting'
  /** The player hears nothing, and still sees and controls the game. */
  | 'deafened';

export type GameOrientation = 'any' | 'landscape' | 'portrait';

export interface GamePresentation {
  immersive: boolean;
  orientation: GameOrientation;
  keepAwake: boolean;
}

export interface GameRankingEntry {
  user: User;
  nickname: string | null;
  rank: number | null;
  totalXp: number;
  wins: number;
  completedRounds: number;
}

export interface GameRankingPage {
  gameId: string;
  spaceId: string;
  limit: number;
  offset: number;
  total: number;
  entries: (GameRankingEntry & { rank: number })[];
  me: GameRankingEntry;
}

export type VeyvoxGameBridgeHostMessage =
  | {
      type: 'host:init';
      protocolVersion: typeof GAME_BRIDGE_PROTOCOL_VERSION;
      gameId: string;
      version: string;
      roomId: string;
      channelId: string;
      spaceId: string;
      user: {
        id: string;
        username: string;
        displayName: string;
        avatarUrl: string | null;
      };
      locale: string;
      reducedMotion: boolean;
      audio: {
        deafened: boolean;
        sfxVolume: number;
      };
      focused: boolean;
      /** Why not, when it is not. */
      focusReason?: GameFocusReason;
      visible: boolean;
      capabilities: GameCapabilities;
      features: GameHostFeatures;
    }
  | {
      type: 'host:ws_invalidated';
      channelId: string;
      gameId: string;
      roomId?: string;
    }
  | {
      type: 'host:audio_changed';
      deafened: boolean;
      sfxVolume: number;
    }
  | {
      type: 'host:focus_changed';
      focused: boolean;
      /** Why not, when it is not. Sent again when only this changes. */
      reason?: GameFocusReason;
    }
  | {
      type: 'host:visibility_changed';
      visible: boolean;
      reason: GameVisibilityReason;
    }
  | ({
      /** What is in effect, which can be less than what was asked for. */
      type: 'host:presentation_changed';
    } & GamePresentation)
  | {
      type: 'host:realtime_opened';
      requestId: string;
      ok: boolean;
      selfId: string;
      maxFastBytes: number;
      maxReliableBytes: number;
      code?: GameRealtimeErrorCode;
    }
  | {
      type: 'host:realtime_peers';
      peers: GameRealtimePeer[];
    }
  | {
      type: 'host:realtime_message';
      from: string;
      channel: GameRealtimeChannelKind;
      data: string | ArrayBuffer;
    }
  | {
      type: 'host:realtime_state';
      state: 'open' | 'reconnecting' | 'closed';
      congested: boolean;
      /** Round trip to the call's server, in milliseconds. Absent until it is known. */
      rttMs?: number;
      /** Voice and video packets that recently got lost on the way here, in percent. An estimate for `fast`. */
      lossPercent?: number;
    }
  | {
      type: 'host:realtime_error';
      code: GameRealtimeErrorCode;
    }
  | {
      type: 'host:audio_sfx_registered';
      id: string;
      ok: boolean;
      code?: 'invalid' | 'too_large' | 'too_many';
    }
  | {
      type: 'host:locale_changed';
      locale: string;
    }
  | {
      type: 'host:api_response';
      requestId: string;
      ok: boolean;
      status: number;
      data?: unknown;
      error?: string;
      code?: string;
    }
  | {
      type: 'host:storage_response';
      requestId: string;
      key: string;
      value: string | null;
    };

export type VeyvoxGameBridgeClientMessage =
  | {
      type: 'game:ready';
      protocolVersion?: number;
    }
  | {
      type: 'game:api_request';
      requestId: string;
      endpoint: 'state' | 'command' | 'ranking';
      method: 'GET' | 'POST';
      query?: Record<string, string>;
      body?: unknown;
    }
  | {
      type: 'game:storage_get';
      requestId: string;
      key: string;
    }
  | {
      type: 'game:storage_set';
      requestId?: string;
      key: string;
      value: string | null;
    }
  | {
      type: 'game:audio_play_sfx';
      assetPath?: string;
      /** Instead of `assetPath`: a sound registered by the game. */
      sfxId?: string;
      volume?: number;
    }
  | {
      type: 'game:audio_register_sfx';
      id: string;
      /** A whole WAV file. */
      wavBytes: ArrayBuffer;
    }
  | {
      type: 'game:audio_music_play';
      assetPath: string;
      volume?: number;
      loop?: boolean;
    }
  | {
      type: 'game:audio_music_pause';
    }
  | {
      type: 'game:audio_music_volume';
      volume: number;
    }
  | {
      type: 'game:leave_room';
    }
  | {
      type: 'game:minimize';
    }
  | {
      type: 'game:realtime_open';
      requestId: string;
    }
  | {
      type: 'game:realtime_send';
      to: string[];
      channel: GameRealtimeChannelKind;
      data: string | ArrayBuffer;
    }
  | {
      type: 'game:realtime_close';
    }
  | {
      /** `KeyboardEvent.code` of a key the game saw, for the voice shortcuts. */
      type: 'game:key_event';
      code: string;
      down: boolean;
    }
  | {
      /** The keys the game uses. Sending it says that the game relays its keys. */
      type: 'game:set_keys';
      codes: string[];
    }
  | ({
      type: 'game:set_presentation';
    } & Partial<GamePresentation>);

interface ParsedSemver {
  major: number;
  minor: number;
  patch: number;
  prerelease: string[];
}

function parseSemver(value: string): ParsedSemver | null {
  const match = SEMVER_PATTERN.exec(value);
  if (!match) return null;
  const majorStr = match[1];
  const minorStr = match[2];
  const patchStr = match[3];
  if (majorStr === undefined || minorStr === undefined || patchStr === undefined) {
    return null;
  }
  const major = Number(majorStr);
  const minor = Number(minorStr);
  const patch = Number(patchStr);
  if (!Number.isSafeInteger(major) || !Number.isSafeInteger(minor) || !Number.isSafeInteger(patch)) {
    return null;
  }
  const prereleaseRaw = match[4];
  const prerelease = prereleaseRaw ? prereleaseRaw.split('.') : [];
  return { major, minor, patch, prerelease };
}

function isNumericIdentifier(id: string): boolean {
  return /^(0|[1-9]\d*)$/.test(id);
}

export function compareSemver(a: string, b: string): -1 | 0 | 1 {
  const parsedA = parseSemver(a);
  if (!parsedA) {
    throw new Error(`Invalid SemVer string: "${a}"`);
  }
  const parsedB = parseSemver(b);
  if (!parsedB) {
    throw new Error(`Invalid SemVer string: "${b}"`);
  }

  if (parsedA.major !== parsedB.major) return parsedA.major < parsedB.major ? -1 : 1;
  if (parsedA.minor !== parsedB.minor) return parsedA.minor < parsedB.minor ? -1 : 1;
  if (parsedA.patch !== parsedB.patch) return parsedA.patch < parsedB.patch ? -1 : 1;

  const preA = parsedA.prerelease;
  const preB = parsedB.prerelease;
  if (preA.length === 0 && preB.length === 0) return 0;
  if (preA.length === 0) return 1;
  if (preB.length === 0) return -1;

  const maxLen = Math.max(preA.length, preB.length);
  for (let i = 0; i < maxLen; i += 1) {
    const idA = preA[i];
    const idB = preB[i];
    if (idA === undefined) return -1;
    if (idB === undefined) return 1;
    if (idA === idB) continue;

    const numA = isNumericIdentifier(idA);
    const numB = isNumericIdentifier(idB);
    if (numA && numB) {
      const nA = Number(idA);
      const nB = Number(idB);
      return nA < nB ? -1 : 1;
    }
    if (numA) return -1;
    if (numB) return 1;
    return idA < idB ? -1 : 1;
  }

  return 0;
}

function isPlainObject(value: unknown): value is Record<string, unknown> {
  return typeof value === 'object' && value !== null && !Array.isArray(value);
}

function isValidHttpUrl(value: unknown): value is string {
  if (typeof value !== 'string' || value.length === 0) return false;
  try {
    const url = new URL(value);
    return url.protocol === 'http:' || url.protocol === 'https:';
  } catch {
    return false;
  }
}

function isSafeRelativeEntryPath(value: unknown): value is string {
  if (typeof value !== 'string' || value.length === 0 || value.length > 256) return false;
  if (value.startsWith('/') || value.startsWith('\\')) return false;
  if (value.includes('\\') || value.includes('\0')) return false;
  if (/^[a-zA-Z]:/.test(value)) return false;

  const segments = value.split('/');
  for (const segment of segments) {
    if (segment.length === 0 || segment === '.' || segment === '..') {
      return false;
    }
  }
  return true;
}

function isNonEmptyString(value: unknown, maxLength: number): value is string {
  return typeof value === 'string' && value.trim().length > 0 && value.length <= maxLength;
}

/** The permissions a manifest asks for. One that declares nothing predates them and gets the first four. */
export function gameManifestPermissions(manifest: GameManifest): GamePluginPermission[] {
  return manifest.permissions ?? [...LEGACY_GAME_PLUGIN_PERMISSIONS];
}

export function gameRoomFeatures(permissions: readonly GamePluginPermission[]): GameRoomFeatures {
  return permissions.includes('realtime.data') ? { realtime: 1 } : {};
}

export function validateGameManifest(
  raw: unknown,
): { ok: true; manifest: GameManifest } | { ok: false; error: string } {
  if (!isPlainObject(raw)) {
    return { ok: false, error: 'Manifest must be a JSON object' };
  }

  if (raw.schemaVersion !== 1) {
    return { ok: false, error: 'Manifest schemaVersion must be 1' };
  }

  if (typeof raw.id !== 'string' || !GAME_ID_PATTERN.test(raw.id)) {
    return { ok: false, error: 'Manifest id must match ^[a-z0-9][a-z0-9-]{1,31}$' };
  }

  if (!isNonEmptyString(raw.name, 64)) {
    return { ok: false, error: 'Manifest name must be a non-empty string (max 64 chars)' };
  }

  if (typeof raw.version !== 'string' || !parseSemver(raw.version)) {
    return { ok: false, error: 'Manifest version must be a valid SemVer string' };
  }

  if (!isNonEmptyString(raw.description, 500)) {
    return { ok: false, error: 'Manifest description must be a non-empty string (max 500 chars)' };
  }

  if (!isNonEmptyString(raw.author, 100)) {
    return { ok: false, error: 'Manifest author must be a non-empty string (max 100 chars)' };
  }

  if (!isNonEmptyString(raw.license, 64)) {
    return { ok: false, error: 'Manifest license must be a non-empty string (max 64 chars)' };
  }

  let apiVersion: number | undefined;
  if (raw.apiVersion !== undefined) {
    if (typeof raw.apiVersion !== 'number' || !GAME_PLUGIN_API_VERSIONS.includes(raw.apiVersion)) {
      return {
        ok: false,
        error: `Manifest apiVersion is not supported by this server (supported: ${GAME_PLUGIN_API_VERSIONS.join(', ')})`,
      };
    }
    apiVersion = raw.apiVersion;
  }

  let permissions: GamePluginPermission[] | undefined;
  if (raw.permissions !== undefined) {
    if (!Array.isArray(raw.permissions)) {
      return { ok: false, error: 'Manifest permissions must be an array' };
    }
    const asked: unknown[] = raw.permissions;
    const unknownPermission = asked.find((entry) => !GAME_PLUGIN_PERMISSIONS.some((permission) => permission === entry));
    if (unknownPermission !== undefined) {
      return {
        ok: false,
        error: `Manifest permissions contains an unknown permission: ${String(unknownPermission).slice(0, 64)}`,
      };
    }
    permissions = GAME_PLUGIN_PERMISSIONS.filter((permission) => asked.includes(permission));
  }

  let homepage: string | undefined;
  if (raw.homepage !== undefined) {
    if (!isValidHttpUrl(raw.homepage)) {
      return { ok: false, error: 'Manifest homepage must be a valid http or https URL' };
    }
    homepage = raw.homepage;
  }

  if (typeof raw.minPlayers !== 'number' || !Number.isSafeInteger(raw.minPlayers) || raw.minPlayers < 1) {
    return { ok: false, error: 'Manifest minPlayers must be an integer >= 1' };
  }

  if (
    typeof raw.maxPlayers !== 'number' ||
    !Number.isSafeInteger(raw.maxPlayers) ||
    raw.maxPlayers < raw.minPlayers
  ) {
    return { ok: false, error: 'Manifest maxPlayers must be an integer >= minPlayers' };
  }

  const capabilities: GameCapabilities = {};
  if (raw.capabilities !== undefined) {
    if (!isPlainObject(raw.capabilities)) {
      return { ok: false, error: 'Manifest capabilities must be an object' };
    }
    if (raw.capabilities.ranking !== undefined) {
      if (typeof raw.capabilities.ranking !== 'boolean') {
        return { ok: false, error: 'Manifest capabilities.ranking must be a boolean' };
      }
      capabilities.ranking = raw.capabilities.ranking;
    }
    if (raw.capabilities.bots !== undefined) {
      if (typeof raw.capabilities.bots !== 'boolean') {
        return { ok: false, error: 'Manifest capabilities.bots must be a boolean' };
      }
      capabilities.bots = raw.capabilities.bots;
    }
  }

  if (!isPlainObject(raw.bundle)) {
    return { ok: false, error: 'Manifest bundle must be an object' };
  }
  if (!isValidHttpUrl(raw.bundle.url)) {
    return { ok: false, error: 'Manifest bundle.url must be a valid http or https URL' };
  }
  if (typeof raw.bundle.sha256 !== 'string' || !SHA256_HEX_PATTERN.test(raw.bundle.sha256)) {
    return { ok: false, error: 'Manifest bundle.sha256 must be a 64-character hex string' };
  }
  if (
    typeof raw.bundle.sizeBytes !== 'number' ||
    !Number.isSafeInteger(raw.bundle.sizeBytes) ||
    raw.bundle.sizeBytes <= 0 ||
    raw.bundle.sizeBytes > GAME_MAX_BUNDLE_BYTES
  ) {
    return {
      ok: false,
      error: `Manifest bundle.sizeBytes must be a positive integer <= ${GAME_MAX_BUNDLE_BYTES}`,
    };
  }

  if (!isPlainObject(raw.entry)) {
    return { ok: false, error: 'Manifest entry must be an object' };
  }
  if (!isSafeRelativeEntryPath(raw.entry.server)) {
    return { ok: false, error: 'Manifest entry.server must be a safe relative path' };
  }
  if (!isSafeRelativeEntryPath(raw.entry.client)) {
    return { ok: false, error: 'Manifest entry.client must be a safe relative path' };
  }
  if (!isSafeRelativeEntryPath(raw.entry.icon)) {
    return { ok: false, error: 'Manifest entry.icon must be a safe relative path' };
  }
  if (!isSafeRelativeEntryPath(raw.entry.cover)) {
    return { ok: false, error: 'Manifest entry.cover must be a safe relative path' };
  }

  let signature: GameManifestSignature | undefined;
  if (raw.signature !== undefined) {
    if (
      !isPlainObject(raw.signature) ||
      !isNonEmptyString(raw.signature.publicKey, 256) ||
      !isNonEmptyString(raw.signature.value, 256)
    ) {
      return { ok: false, error: 'Manifest signature must have a publicKey and a value' };
    }
    signature = { publicKey: raw.signature.publicKey, value: raw.signature.value };
  }

  const manifest: GameManifest = {
    schemaVersion: 1,
    ...(apiVersion !== undefined ? { apiVersion } : {}),
    ...(permissions !== undefined ? { permissions } : {}),
    id: raw.id,
    name: raw.name.trim(),
    version: raw.version,
    description: raw.description.trim(),
    author: raw.author.trim(),
    license: raw.license.trim(),
    ...(homepage !== undefined ? { homepage } : {}),
    minPlayers: raw.minPlayers,
    maxPlayers: raw.maxPlayers,
    capabilities,
    bundle: {
      url: raw.bundle.url,
      sha256: raw.bundle.sha256.toLowerCase(),
      sizeBytes: raw.bundle.sizeBytes,
    },
    entry: {
      server: raw.entry.server,
      client: raw.entry.client,
      icon: raw.entry.icon,
      cover: raw.entry.cover,
    },
    ...(signature !== undefined ? { signature } : {}),
  };

  return { ok: true, manifest };
}
