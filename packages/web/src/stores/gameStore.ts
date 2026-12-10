import { create } from 'zustand';
import type { AvailableGameInfo, GameRoomSummary } from '@veyvox/shared/src/games';
import { api } from '../api/client';

/** Origin scopes the current-server cache, never an alternate API route. */
export interface GameTarget {
  userId: string;
  channelId: string;
  spaceId: string;
  origin: string;
}

export interface JoinedGameRoom {
  gameId: string;
  version: string;
  roomId: string;
}

export interface LastGameInvalidation {
  channelId: string;
  gameId: string;
  roomId: string;
}

interface GameState {
  supported: boolean;
  target: GameTarget | null;
  connected: boolean;
  availableGames: AvailableGameInfo[];
  channelRooms: GameRoomSummary[];
  joinedRoom: JoinedGameRoom | null;
  focused: boolean;
  /** Token leases attest actual mounted large game views; never persisted. */
  presentedViews: Set<symbol>;
  invalidatedSeq: number;
  lastInvalidated: LastGameInvalidation | null;
  setSupported: (supported: boolean) => void;
  bind: (target: GameTarget | null, connected: boolean) => void;
  loadAvailableGames: (spaceId: string) => Promise<void>;
  loadChannelRooms: (channelId: string) => Promise<void>;
  createAndJoinRoom: (gameId: string, body?: unknown) => Promise<{ roomId: string; version: string } | null>;
  joinRoom: (room: JoinedGameRoom) => void;
  leaveRoom: () => void;
  setFocused: (focused: boolean) => void;
  presentView: (token: symbol) => void;
  unpresentView: (token: symbol) => void;
  onWsGameUpdated: (channelId: string, gameId: string, roomId: string, roomListChanged?: boolean) => void;
  onWsSpaceGamesUpdated: (spaceId: string) => void;
  reset: () => void;
}

let epoch = 0;
let availableRun = 0;
let roomsRun = 0;

function sameTarget(a: GameTarget | null, b: GameTarget | null): boolean {
  return (
    a === b ||
    (!!a &&
      !!b &&
      a.userId === b.userId &&
      a.channelId === b.channelId &&
      a.spaceId === b.spaceId &&
      a.origin === b.origin)
  );
}

function sameSpaceOwner(a: GameTarget | null, b: GameTarget | null): boolean {
  return (
    !!a &&
    !!b &&
    a.userId === b.userId &&
    a.spaceId === b.spaceId &&
    a.origin === b.origin
  );
}

export const useGameStore = create<GameState>((set, get) => ({
  supported: false,
  target: null,
  connected: false,
  availableGames: [],
  channelRooms: [],
  joinedRoom: null,
  focused: false,
  presentedViews: new Set<symbol>(),
  invalidatedSeq: 0,
  lastInvalidated: null,

  setSupported: (supported) => {
    if (!supported) {
      epoch++;
      availableRun++;
      roomsRun++;
      set({
        supported: false,
        availableGames: [],
        channelRooms: [],
        joinedRoom: null,
        focused: false,
        presentedViews: new Set<symbol>(),
        lastInvalidated: null,
      });
      return;
    }
    set({ supported: true });
  },

  bind: (rawTarget, connected) => {
    const target =
      rawTarget && rawTarget.origin === window.location.origin ? rawTarget : null;
    const prev = get().target;
    if (!sameTarget(target, prev)) {
      epoch++;
      roomsRun++;
      const keepAvailable = sameSpaceOwner(target, prev);
      if (!keepAvailable) {
        availableRun++;
      }
      set({
        target,
        connected: target ? connected : false,
        channelRooms: [],
        joinedRoom: null,
        focused: false,
        presentedViews: new Set<symbol>(),
        lastInvalidated: null,
        ...(keepAvailable ? {} : { availableGames: [] }),
      });
      return;
    }
    set({ connected: target ? connected : false });
  },

  loadAvailableGames: async (spaceId) => {
    const currentEpoch = epoch;
    const run = ++availableRun;
    try {
      const response = await api.games.available(spaceId);
      const currentTarget = get().target;
      if (
        epoch !== currentEpoch ||
        run !== availableRun ||
        (currentTarget && currentTarget.spaceId !== spaceId)
      ) {
        return;
      }
      set({ availableGames: response.games });
    } catch {
      // Callers may retry; keep existing state on transient errors.
    }
  },

  loadChannelRooms: async (channelId) => {
    const currentEpoch = epoch;
    const run = ++roomsRun;
    try {
      const response = await api.games.channelRooms(channelId);
      const currentTarget = get().target;
      if (
        epoch !== currentEpoch ||
        run !== roomsRun ||
        (currentTarget && currentTarget.channelId !== channelId)
      ) {
        return;
      }
      set({ channelRooms: response.rooms });
    } catch {
      // Keep existing list on transient errors.
    }
  },

  createAndJoinRoom: async (gameId, body) => {
    const { target, connected } = get();
    if (!target || !connected) return null;
    const currentEpoch = epoch;
    const channelId = target.channelId;
    const created = await api.games.createRoom(channelId, gameId, body);
    if (epoch !== currentEpoch) return null;
    set({
      joinedRoom: { gameId, version: created.version, roomId: created.roomId },
      focused: true,
    });
    await get().loadChannelRooms(channelId);
    return { roomId: created.roomId, version: created.version };
  },

  joinRoom: (room) => {
    set({
      joinedRoom: { gameId: room.gameId, version: room.version, roomId: room.roomId },
      focused: true,
    });
  },

  leaveRoom: () => {
    set({ joinedRoom: null, focused: false });
  },

  setFocused: (focused) => {
    set({ focused });
  },

  presentView: (token) => {
    set((state) => {
      if (state.presentedViews.has(token)) return state;
      const next = new Set(state.presentedViews);
      next.add(token);
      return { presentedViews: next };
    });
  },

  unpresentView: (token) => {
    set((state) => {
      if (!state.presentedViews.has(token)) return state;
      const next = new Set(state.presentedViews);
      next.delete(token);
      return { presentedViews: next };
    });
  },

  onWsGameUpdated: (channelId, gameId, roomId, roomListChanged) => {
    const target = get().target;
    if (!target || target.channelId !== channelId) return;
    set((state) => ({
      invalidatedSeq: state.invalidatedSeq + 1,
      lastInvalidated: { channelId, gameId, roomId },
    }));
    if (roomListChanged) {
      void get().loadChannelRooms(channelId);
    }
  },

  onWsSpaceGamesUpdated: (spaceId) => {
    const target = get().target;
    if (!target || target.spaceId !== spaceId) return;
    void get().loadAvailableGames(spaceId);
  },

  reset: () => {
    epoch++;
    availableRun++;
    roomsRun++;
    set({
      supported: false,
      target: null,
      connected: false,
      availableGames: [],
      channelRooms: [],
      joinedRoom: null,
      focused: false,
      presentedViews: new Set<symbol>(),
      invalidatedSeq: 0,
      lastInvalidated: null,
    });
  },
}));
