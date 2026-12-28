import type {
  GameCapabilities,
  GamePluginPermission,
  GameRoomSummary,
  OptionalGamePermission,
} from './gamePluginApi.js';
import type { User } from './types.js';

export type * from './gamePluginApi.js';
export const GAME_BRIDGE_PROTOCOL_VERSION = 1 as const;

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
  /** What it can do without, and an admin decides. */
  optionalPermissions: OfferedGamePermission[];
  /** An update that asks for more than that and waits for an admin. */
  pendingUpdate: PendingGameUpdate | null;
}

export interface OfferedGamePermission {
  permission: OptionalGamePermission;
  allowed: boolean;
  /** No admin has said anything about it yet. */
  undecided: boolean;
}

export type OptionalGameDecisions = Partial<Record<OptionalGamePermission, boolean>>;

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
  optionalPermissions: OptionalGamePermission[];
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
  /** Players get a channel to each other. */
  realtime?: 1;
  /** An admin allowed that they are connected directly, and see each other's address. */
  realtimeDirect?: 1;
  /** The rules of the game are calculated on the server. */
  realtimeSimulation?: 1;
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
  /** The game can have the channel as a `MessagePort`. Only with `realtime`. */
  realtimePort?: 1;
}

export type GameRealtimeChannelKind = 'fast' | 'reliable';

export interface GameRealtimePeer {
  userId: string;
  displayName: string;
  avatarUrl: string | null;
  /** False while a peer who dropped still has time to come back. */
  connected: boolean;
  /** Their place in the room, which they keep when they drop. */
  seat: number;
  /** `fast` goes from browser to browser, not through the server. Absent when it does not. */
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
      /** The others. */
      peers: GameRealtimePeer[];
      /** One's own seat. */
      seat: number;
      /** Steps per second of the rules on the server, if they are calculated there. */
      ticksPerSecond?: number;
    }
  | {
      type: 'host:realtime_message';
      /** A user id, or `game` for the rules on the server. */
      from: string;
      channel: GameRealtimeChannelKind;
      data: string | ArrayBuffer;
    }
  | {
      type: 'host:realtime_state';
      state: 'open' | 'reconnecting' | 'closed';
      congested: boolean;
      /** Round trip to the server, in milliseconds. Absent until it is known. */
      rttMs?: number;
      /** Fast messages that got lost lately, on the way there or back, in percent. */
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
      /** The answer brings a `MessagePort`, and all other `realtime` messages go through it. */
      port?: boolean;
    }
  | {
      type: 'game:realtime_send';
      /** User ids, everybody else, or the rules of the game on the server. */
      to: string[] | 'all' | 'game';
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
