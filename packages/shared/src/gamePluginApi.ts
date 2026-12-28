/**
 * Everything the author of a Veyvox game needs to type: the manifest, the host
 * API given to `createGamePlugin(host)` and the object it returns.
 *
 * This file holds types only and imports nothing, so a game can copy it as it is. The rules behind
 * the types are in docs/systems/games-platform.md. A version of the plugin API only
 * grows by optional members. Version 2 is for modules in WebAssembly: an `entry.server`
 * that ends in `.wasm`, and `entry.simulation`.
 */

/** What a plugin may ask for in its manifest. */
export type GamePluginPermission =
  /** `host.isUserInVoice()` */
  | 'voice.presence'
  /** `host.getProfiles()` */
  | 'profiles.read'
  /** `host.progression.readRanking()` */
  | 'ranking.read'
  /** `host.progression.settleRound()` */
  | 'ranking.write'
  /** `game:realtime_open` in the web client: messages in real time, and the simulation. */
  | 'realtime.data';

/** What a game asks for and works without. An admin allows or refuses it. */
export type OptionalGamePermission =
  /** Players connect to each other directly and see each other's address. */
  | 'realtime.direct';

// ─── Manifest ────────────────────────────────────────────────────────────────

export interface GameCapabilities {
  ranking?: boolean;
  bots?: boolean;
}

export interface GameBundleInfo {
  url: string;
  sha256: string;
  sizeBytes: number;
}

export interface GameEntryPaths {
  server: string;
  client: string;
  icon: string;
  cover: string;
  /** The rules of the match in WebAssembly, which the server calculates 128 times a second. */
  simulation?: string;
}

/** Ed25519 signature over `<id>\n<version>\n<bundle.sha256>`. */
export interface GameManifestSignature {
  /** Public key, SPKI DER in base64. */
  publicKey: string;
  /** Signature in base64. */
  value: string;
}

export interface GameManifest {
  schemaVersion: 1;
  /** Host API version the server entry is written for. Default 1. */
  apiVersion?: 1 | 2;
  /**
   * What the game uses. A call that needs an undeclared permission throws.
   * Without this field the plugin gets, and asks for, the four that existed
   * before it: everything but `realtime.data`.
   */
  permissions?: GamePluginPermission[];
  /** What the game works without. */
  optionalPermissions?: OptionalGamePermission[];
  id: string;
  name: string;
  version: string;
  description: string;
  author: string;
  license: string;
  homepage?: string;
  minPlayers: number;
  maxPlayers: number;
  capabilities: GameCapabilities;
  bundle: GameBundleInfo;
  entry: GameEntryPaths;
  /** Once a game was signed, a server only updates it to versions signed with the same key. */
  signature?: GameManifestSignature;
}

// ─── Host API ────────────────────────────────────────────────────────────────

export type GameRoomPhase = 'lobby' | 'playing' | 'finished';

export interface GameRoomSummary {
  roomId: string;
  gameId: string;
  version: string;
  phase: GameRoomPhase;
  playerCount: number;
  maxPlayers: number;
  hostId: string | null;
  hostName: string | null;
}

export type GameRoundOutcome = 'completed' | 'abandoned' | 'unranked';

export interface GameRoundParticipantInput {
  userId: string;
  place: number | null;
  score: number | null;
  xp: number;
  outcome: GameRoundOutcome;
  team?: number | null;
}

export interface GameRoundSettlementInput {
  roundId: string;
  spaceId: string;
  channelId: string | null;
  scoringVersion?: number;
  mode?: string | null;
  finishedAt?: string | number;
  participants: GameRoundParticipantInput[];
}

export interface SettledGameParticipant {
  userId: string;
  place: number | null;
  team: number | null;
  score: number | null;
  xp: number;
  outcome: GameRoundOutcome;
}

export interface SettledGameRound {
  roundId: string;
  status: 'credited';
  participants: SettledGameParticipant[];
}

/** One line of the ranking, with the part of the account a game may rely on. */
export interface GameHostRankingEntry {
  user: { id: string; username: string; displayName: string | null; avatar: string | null; avatarColor: string | null };
  nickname: string | null;
  rank: number | null;
  totalXp: number;
  wins: number;
  completedRounds: number;
}

export interface GameHostRankingPage {
  gameId: string;
  spaceId: string;
  limit: number;
  offset: number;
  total: number;
  entries: (GameHostRankingEntry & { rank: number })[];
  me: GameHostRankingEntry;
}

export interface SanitizedGameProfile {
  userId: string;
  username: string;
  displayName: string;
  nickname: string | null;
  avatarUrl: string | null;
  avatarColor: string;
}

export interface GameHostLogger {
  info(message: string, meta?: Record<string, unknown>): void;
  warn(message: string, meta?: Record<string, unknown>): void;
  error(message: string, meta?: Record<string, unknown>): void;
}

export interface GameHostProgression {
  settleRound(input: GameRoundSettlementInput): SettledGameRound;
  readRanking(
    spaceId: string,
    viewerUserId: string,
    page: { limit: number; offset: number },
  ): GameHostRankingPage;
}

/** Every method answers synchronously. Arguments and results are plain JSON values. */
export interface GameHostContext {
  gameId: string;
  version: string;
  getChannelSpaceId(channelId: string): string | null;
  isUserInVoice(channelId: string, userId: string): boolean;
  notifyChannel(channelId: string, roomId: string, roomListChanged?: boolean): void;
  /** Says something to the simulation of a room. */
  tellSimulation?(roomId: string, message: unknown): void;
  getProfiles(spaceId: string, userIds: string[]): Record<string, SanitizedGameProfile>;
  progression: GameHostProgression;
  log: GameHostLogger;
}

// ─── Plugin ──────────────────────────────────────────────────────────────────

/** An error whose message is one of the server's error codes reaches the player as that code. */
export interface VeyvoxGameServerPlugin {
  createRoom(
    channelId: string,
    userId: string,
    body: unknown,
    query: Record<string, string>,
  ): { roomId: string; result: unknown; /** For the simulation, when it starts. */ simulation?: unknown };
  getState(
    roomId: string,
    channelId: string,
    userId: string,
    query: Record<string, string>,
  ): unknown;
  handleCommand(
    roomId: string,
    channelId: string,
    userId: string,
    body: unknown,
    query: Record<string, string>,
  ): unknown;
  /** What the simulation of a room said. */
  handleSimulation?(roomId: string, channelId: string, message: unknown): void;
  listRooms(channelId: string): GameRoomSummary[];
  hasActiveRooms?(): boolean;
  tick(): void;
  dispose(): void;
}

/** The server entry exports this as `createGamePlugin`. */
export type GamePluginFactory = (host: GameHostContext) => VeyvoxGameServerPlugin;
