import { create } from 'zustand';
import type { AvailableGameInfo, ChannelGameRoom, GameRoomFeatures } from '@veyvox/shared/src/games';
import { api } from '../api/client';
import { useUIStore } from './uiStore';
import i18n from '../i18n';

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
  /** What the room's version may use; it does not change while the room is open. */
  features?: GameRoomFeatures;
}

/** A room to enter as soon as this client is in its voice channel. */
export interface GameRoomRequest {
  channelId: string;
  gameId: string;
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
  channelRooms: ChannelGameRoom[];
  joinedRoom: JoinedGameRoom | null;
  requestedRoom: GameRoomRequest | null;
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
  /**
   * Enters a room known only by its ids, from outside the call or in it. Waits
   * for the voice connection, then for the channel's room list: a room that
   * ended meanwhile is reported instead of opened. Leaving or switching voice
   * drops the request.
   */
  requestRoom: (request: GameRoomRequest) => void;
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

/**
 * The server lists rooms only to participants it has seated, and a request can
 * overtake the `voice_join` that seats this client.
 */
const REQUEST_RETRY_MS = 500;
const REQUEST_ATTEMPTS = 6;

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

/** Loads the room list until it answers a pending request, or the request is moot. */
async function resolveRequest(request: GameRoomRequest): Promise<void> {
  for (let attempt = 0; attempt < REQUEST_ATTEMPTS; attempt++) {
    const { requestedRoom, connected, loadChannelRooms } = useGameStore.getState();
    if (requestedRoom !== request || !connected) return;
    await loadChannelRooms(request.channelId);
    if (useGameStore.getState().requestedRoom !== request) return;
    await new Promise((resolve) => setTimeout(resolve, REQUEST_RETRY_MS));
  }
  // Given up on: opening the game minutes from now would come out of nowhere.
  useGameStore.setState((state) => (state.requestedRoom === request ? { requestedRoom: null } : state));
}

/** The open game is what the user is looking at, not minimized nor behind another page. */
export function isGameOnScreen(state: Pick<GameState, 'joinedRoom' | 'focused' | 'presentedViews'>): boolean {
  return state.joinedRoom !== null && state.focused && state.presentedViews.size > 0;
}

export const useGameStore = create<GameState>((set, get) => ({
  supported: false,
  target: null,
  connected: false,
  availableGames: [],
  channelRooms: [],
  joinedRoom: null,
  requestedRoom: null,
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
        requestedRoom: null,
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
    } else {
      set({ connected: target ? connected : false });
    }
    const request = get().requestedRoom;
    if (!request) return;
    if (request.channelId !== target?.channelId) set({ requestedRoom: null });
    else if (get().connected) void resolveRequest(request);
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
      const request = get().requestedRoom;
      if (request?.channelId !== channelId) return;
      const room = response.rooms.find((r) => r.gameId === request.gameId && r.roomId === request.roomId);
      set({ requestedRoom: null });
      if (room) get().joinRoom(room);
      else useUIStore.getState().addToast(i18n.t('errors:game_room_not_found'), 'info');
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
      joinedRoom: { gameId, version: created.version, roomId: created.roomId, features: created.features },
      focused: true,
    });
    await get().loadChannelRooms(channelId);
    return { roomId: created.roomId, version: created.version };
  },

  joinRoom: (room) => {
    set({
      joinedRoom: { gameId: room.gameId, version: room.version, roomId: room.roomId, features: room.features },
      focused: true,
    });
  },

  requestRoom: (request) => {
    set({ requestedRoom: request });
    const { target, connected } = get();
    if (target?.channelId === request.channelId && connected) void resolveRequest(request);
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
      requestedRoom: null,
      focused: false,
      presentedViews: new Set<symbol>(),
      invalidatedSeq: 0,
      lastInvalidated: null,
    });
  },
}));
