/**
 * What `veyvox.js` has for a game. Copy this file into the source of a game that is written in
 * TypeScript; the server brings `veyvox.js` itself. `server.d.ts` beside it has the manifest and the
 * server part.
 */

/** A file of the game, such as `sounds/hit.ogg`, from the folder of its page. */
type GameFile = string;
type Query = Record<string, string | number | boolean>;
/** Takes the listener away again. */
type Stop = () => void;

/**
 * Opens the way to Veyvox. `null` in a page that is not within another one. Within a page that is
 * not Veyvox nobody answers, and it waits forever.
 */
export function open(): Promise<Veyvox | null>;

/** Something that Veyvox, or the server of the game, did not do. */
export class VeyvoxError extends Error {
  /**
   * Why: a code of the server such as `game_room_not_found`, `game_voice_required`, `game_crashed` or
   * `game_disabled`, `unreachable` if it did not answer, and `not_permitted`, `closed`,
   * `invalid`, `too_large`, `too_many` or `replaced`.
   */
  readonly code: string;
  /** As in HTTP, for an answer of the server. Otherwise 0. */
  readonly status: number;
}

export interface Veyvox {
  readonly game: { readonly id: string; readonly version: string };
  readonly room: { readonly id: string; readonly channelId: string; readonly spaceId: string };
  /** Who plays here. */
  readonly user: {
    readonly id: string;
    readonly username: string;
    readonly displayName: string;
    readonly avatarUrl: string | null;
  };
  /** The language of Veyvox, such as `pt-BR`. */
  readonly locale: string;
  /** Whether to move less. */
  readonly reducedMotion: boolean;
  /** How loud sounds are, 1 for as they are. `sounds` follows it by itself. */
  readonly audio: Audio;
  /** Whether whoever plays is with the game. If not, `focusLostTo` says what took them away. */
  readonly isFocused: boolean;
  readonly focusLostTo: 'hidden' | 'window' | 'covered' | 'reconnecting' | 'deafened' | null;
  /** Whether the game is on the screen. Draw nothing while it is not. */
  readonly isVisible: boolean;
  readonly visibility: 'shown' | 'minimized' | 'navigated' | 'page_hidden';
  /** How the game has the screen, see `present`. */
  readonly presentation: Presentation;
  /** Kept on this computer only. */
  readonly storage: Storage;
  readonly sounds: Sounds;

  /** Something in the room is different, or can be after a break: ask for its state again. */
  on(type: 'changed', listener: () => void): Stop;
  on(type: 'focus' | 'visibility', listener: (isSo: boolean) => void): Stop;
  on(type: 'audio', listener: (audio: Audio) => void): Stop;
  on(type: 'locale', listener: (locale: string) => void): Stop;
  on(type: 'presentation', listener: (presentation: Presentation) => void): Stop;

  /** What `getState` of the server part says to this player. */
  state<T = unknown>(query?: Query): Promise<T>;
  /** Does something in the room: `handleCommand` of the server part. */
  command<T = unknown>(body: unknown, query?: Query): Promise<T>;
  /** The ranking of the space: up to 50 entries, 25 if nothing is said. */
  ranking(query?: { limit?: number; offset?: number }): Promise<Ranking>;

  /**
   * Connects to the rules on the server and to the other players. There is one connection: asking
   * again ends the one before.
   */
  connect(): Promise<Line>;

  /** How the game wants the screen. What is left out is not wanted. */
  present(wanted: Partial<Presentation>): void;
  /** The `KeyboardEvent.code`s the game uses, so that Veyvox can say which ones it needs itself. */
  useKeys(codes: Iterable<string>): void;
  /** Shows the call, and goes on. */
  minimize(): void;
  /** Leaves the room. */
  leave(): void;
}

/** All that a game gets to know of an account. */
export interface Profile {
  readonly userId: string;
  readonly username: string;
  /** The name of the account, or the username if it has none. */
  readonly displayName: string;
  /** The name in the space. */
  readonly nickname: string | null;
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

export interface Ranking {
  readonly gameId: string;
  readonly spaceId: string;
  readonly limit: number;
  readonly offset: number;
  /** How many people have a place. */
  readonly total: number;
  readonly entries: readonly Rank[];
  /** Whoever plays here, also if they are on another page or have no place. */
  readonly me: Rank;
}

export interface Audio {
  readonly isDeafened: boolean;
  readonly volume: number;
}

export interface Presentation {
  /** All of the screen. Only on phones. */
  readonly immersive: boolean;
  readonly orientation: 'any' | 'landscape' | 'portrait';
  /** The screen does not go dark. */
  readonly keepAwake: boolean;
}

export interface Storage {
  get(key: string): string | null;
  /** Keys have up to 128 letters, values up to 32 KiB, and everything together 1 MiB. Throws otherwise. */
  set(key: string, value: string | null): void;
  remove(key: string): void;
}

export interface Sounds {
  /** `volume` goes from 0 to 1. */
  play(file: GameFile, options?: { volume?: number }): void;
  /** Keeps a WAV that the game made: up to 1 MiB and 10 s, and 64 of them with 120 s together. */
  make(id: string, wav: ArrayBuffer | ArrayBufferView): Promise<void>;
  playMade(id: string, options?: { volume?: number }): void;
  /** One piece at a time. It pauses by itself while nobody looks at the game. */
  playMusic(file: GameFile, options?: { volume?: number; loop?: boolean }): void;
  pauseMusic(): void;
  setMusicVolume(volume: number): void;
}

export interface Peer {
  readonly id: string;
  readonly displayName: string;
  readonly avatarUrl: string | null;
  /** Theirs for as long as they are in the room. */
  readonly seat: number;
  readonly isConnected: boolean;
}

export interface Message {
  readonly data: string | ArrayBuffer;
  /** A user id, or `game` for the rules on the server. */
  readonly from: string;
  readonly reliable: boolean;
}

export interface Line {
  /** One's own place. */
  readonly seat: number;
  /** The other players. */
  readonly peers: readonly Peer[];
  /** Whether messages arrive. It comes back by itself. */
  readonly isOpen: boolean;
  /** Whether more is sent than this network carries. */
  readonly isCongested: boolean;
  /** How many steps of the rules there are in a second, if there are rules on the server. */
  readonly ticksPerSecond: number | null;
  /**
   * The time of the room on the server, in milliseconds. It is steady and never goes back while
   * the connection is open. With rules on the server step `n` happens at `n * 1000 / ticksPerSecond`.
   * After `away` it goes on as before, and is found anew before `open`: it can jump then.
   */
  readonly time: number;
  /** To the server and back, in milliseconds, and how much that varies. */
  readonly roundTrip: number;
  readonly jitter: number;
  /** The part of the fast messages that got lost lately, from 0 to 1. */
  readonly loss: number;

  on(type: 'message', listener: (message: Message) => void): Stop;
  on(type: 'peers', listener: (peers: readonly Peer[]) => void): Stop;
  /** It is there again. What was sent meanwhile did not arrive. */
  on(type: 'open', listener: () => void): Stop;
  on(type: 'away', listener: () => void): Stop;
  on(type: 'congested', listener: (isCongested: boolean) => void): Stop;
  /** `rate_limited` or `not_peer`: something was not sent. */
  on(type: 'error', listener: (error: { readonly code: string }) => void): Stop;
  /**
   * It is over. `code` is `null` if the game closed it, `closed` if the room or the call ended, and
   * `not_permitted` if this person may not be in it any more.
   */
  on(type: 'close', listener: (end: { readonly code: string | null }) => void): Stop;

  /**
   * Sends something: to the rules on the server, to all other players, or to some of them by id.
   * Fast messages have up to 1,100 bytes and may get lost or overtaken; reliable ones have up to
   * 16 KiB. Says whether there is a connection to send it on.
   */
  send(
    data: string | ArrayBuffer | ArrayBufferView,
    options?: { to?: 'game' | 'all' | string | readonly string[]; reliable?: boolean },
  ): boolean;
  close(): void;
}
