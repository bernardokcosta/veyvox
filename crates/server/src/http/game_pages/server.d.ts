/**
 * What a game has to know besides its page: its manifest, the host that `createGamePlugin(host)`
 * gets, and the object it returns. Types only: copy this file into the source of a game that is
 * written in TypeScript. `docs/systems/games-platform.md` says what everything does.
 */

/** What a game may ask for in its manifest. A call without its permission throws. */
export type GamePermission =
  /** `host.isUserInVoice` */
  | 'voice.presence'
  /** `host.getProfiles` */
  | 'profiles.read'
  /** `host.progression.readRanking` */
  | 'ranking.read'
  /** `host.progression.settleRound` */
  | 'ranking.write'
  /** Messages in real time, the simulation and `host.tellSimulation` */
  | 'realtime.data';

export interface GameManifest {
  readonly api: 1;
  readonly id: string;
  readonly name: string;
  readonly version: string;
  readonly description: string;
  readonly author: string;
  readonly license: string;
  readonly homepage?: string;
  readonly minPlayers: number;
  readonly maxPlayers: number;
  readonly permissions: readonly GamePermission[];
  readonly capabilities: { readonly ranking?: boolean; readonly bots?: boolean };
  readonly bundle: { readonly url: string; readonly sha256: string; readonly sizeBytes: number };
  /** Paths in the bundle. */
  readonly entry: {
    readonly server: string;
    readonly client: string;
    readonly icon: string;
    readonly cover: string;
  };
  /** Rules that the server calculates many times a second. Needs `realtime.data`. */
  readonly simulation?: { readonly module: string; readonly ticksPerSecond: number };
  /** Ed25519 over `<id>\n<version>\n<bundle.sha256>`, both in base64. */
  readonly signature?: { readonly publicKey: string; readonly value: string };
}

export interface GameRoom {
  readonly roomId: string;
  readonly gameId: string;
  readonly version: string;
  readonly phase: 'lobby' | 'playing' | 'finished';
  readonly playerCount: number;
  readonly maxPlayers: number;
  readonly hostId: string | null;
  readonly hostName: string | null;
}

/** All that a game gets to know of an account. */
export interface Profile {
  readonly userId: string;
  readonly username: string;
  /** The name of the account, or the username if it has none. */
  readonly displayName: string;
  /** The name in the space. */
  readonly nickname: string | null;
  /** An address that the page can show. */
  readonly avatarUrl: string | null;
  readonly avatarColor: string;
}

export interface Rank {
  readonly user: Profile;
  /** `null` for who did not finish a round. */
  readonly rank: number | null;
  readonly totalXp: number;
  readonly wins: number;
  readonly completedRounds: number;
}

/** What `host.progression.readRanking` and `veyvox.ranking` answer. */
export interface Ranking {
  readonly gameId: string;
  readonly spaceId: string;
  readonly limit: number;
  readonly offset: number;
  /** How many people have a place. */
  readonly total: number;
  readonly entries: readonly Rank[];
  /** Whoever asks, also if they are on another page or have no place. */
  readonly me: Rank;
}

export interface Participant {
  readonly userId: string;
  /** From 1. Several people can share one. */
  readonly place: number | null;
  readonly team?: number | null;
  readonly score: number | null;
  readonly xp: number;
  /** All but `completed` have no place and no XP. */
  readonly outcome: 'completed' | 'abandoned' | 'unranked';
}

export interface Round {
  /** The same id again counts nothing and answers what was stored the first time. */
  readonly roundId: string;
  readonly spaceId: string;
  readonly channelId?: string | null;
  readonly scoringVersion?: number;
  /** Milliseconds, or an ISO text. */
  readonly finishedAt?: number | string;
  readonly participants: readonly Participant[];
}

export interface SettledRound {
  readonly roundId: string;
  readonly status: 'credited';
  readonly participants: readonly Required<Participant>[];
}

/** Everything answers at once, and takes and gives plain JSON. */
export interface GameHost {
  readonly gameId: string;
  readonly version: string;
  getChannelSpaceId(channelId: string): string | null;
  isUserInVoice(channelId: string, userId: string): boolean;
  /** Something in the room is different: the pages ask for its state again. */
  notifyChannel(channelId: string, roomId: string, roomListChanged?: boolean): void;
  tellSimulation(roomId: string, message: unknown): void;
  /** By id. Whoever does not exist is left out. */
  getProfiles(spaceId: string, userIds: readonly string[]): Record<string, Profile>;
  readonly progression: {
    /** Throws an error with the name `GameProgressionError` if something in it is not right. */
    settleRound(round: Round): SettledRound;
    readRanking(spaceId: string, userId: string, page: { limit: number; offset: number }): Ranking;
  };
  readonly log: Readonly<Record<'info' | 'warn' | 'error', (message: string, details?: unknown) => void>>;
}

type Query = Readonly<Record<string, string>>;

/** What `createGamePlugin(host)` returns. Any method may return a promise of its answer. */
export interface GamePlugin {
  /** `result` goes to who asked, `simulation` to `start` of the simulation. */
  createRoom(
    channelId: string,
    userId: string,
    body: unknown,
    query: Query,
  ): { roomId: string; result: unknown; simulation?: unknown };
  /** What this person may see. */
  getState(roomId: string, channelId: string, userId: string, query: Query): unknown;
  handleCommand(roomId: string, channelId: string, userId: string, body: unknown, query: Query): unknown;
  listRooms(channelId: string): readonly GameRoom[];
  /** Called every second. */
  tick(): void;
  dispose(): void;
  hasActiveRooms?(): boolean;
  /** What the simulation said, or `{ failed }` if it broke. */
  handleSimulation?(roomId: string, channelId: string, message: unknown): void;
}
