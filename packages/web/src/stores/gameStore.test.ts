import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { AvailableGameInfo, GameRoomSummary } from '@veyvox/shared/src/games';
import { api } from '../api/client';
import { useGameStore, type GameTarget } from './gameStore';
import { useUIStore } from './uiStore';

const ORIGIN = window.location.origin;

function makeTarget(overrides: Partial<GameTarget> = {}): GameTarget {
  return {
    userId: 'user-1',
    channelId: 'ch-1',
    spaceId: 'sp-1',
    origin: ORIGIN,
    ...overrides,
  };
}

const sampleGame: AvailableGameInfo = {
  id: 'juno',
  name: 'Juno',
  version: '1.0.0',
  description: 'Card game',
  author: 'Veyvox',
  minPlayers: 2,
  maxPlayers: 6,
  capabilities: { ranking: true, bots: true },
  iconUrl: '/api/games/juno/icon',
  coverUrl: '/api/games/juno/cover',
};

const sampleRoom: GameRoomSummary = {
  roomId: 'room-1',
  gameId: 'juno',
  version: '1.0.0',
  phase: 'lobby',
  playerCount: 2,
  maxPlayers: 6,
  hostId: 'user-2',
  hostName: 'Alice',
};

describe('useGameStore', () => {
  beforeEach(() => {
    useGameStore.getState().reset();
    vi.restoreAllMocks();
  });

  afterEach(() => {
    useGameStore.getState().reset();
  });

  it('loads available games and channel rooms without joining any room', async () => {
    vi.spyOn(api.games, 'available').mockResolvedValue({ games: [sampleGame] });
    vi.spyOn(api.games, 'channelRooms').mockResolvedValue({ rooms: [sampleRoom] });

    const store = useGameStore.getState();
    store.setSupported(true);
    store.bind(makeTarget(), true);

    await store.loadAvailableGames('sp-1');
    await store.loadChannelRooms('ch-1');

    const state = useGameStore.getState();
    expect(state.supported).toBe(true);
    expect(state.availableGames).toEqual([sampleGame]);
    expect(state.channelRooms).toEqual([sampleRoom]);
    // Non-joined users receive room summaries for mosaic tiles but do not auto-join or focus
    expect(state.joinedRoom).toBeNull();
    expect(state.focused).toBe(false);
  });

  it('joins and leaves an existing room and tracks focus and presented views', () => {
    const store = useGameStore.getState();
    store.bind(makeTarget(), true);

    store.joinRoom({ gameId: 'juno', version: '1.0.0', roomId: 'room-1' });
    expect(useGameStore.getState().joinedRoom).toEqual({
      gameId: 'juno',
      version: '1.0.0',
      roomId: 'room-1',
    });
    expect(useGameStore.getState().focused).toBe(true);

    const token = Symbol('stage');
    store.presentView(token);
    expect(useGameStore.getState().presentedViews.has(token)).toBe(true);

    store.setFocused(false);
    expect(useGameStore.getState().focused).toBe(false);
    expect(useGameStore.getState().joinedRoom).not.toBeNull();

    store.unpresentView(token);
    expect(useGameStore.getState().presentedViews.has(token)).toBe(false);

    store.leaveRoom();
    expect(useGameStore.getState().joinedRoom).toBeNull();
    expect(useGameStore.getState().focused).toBe(false);
  });

  it('creates and joins a room and refreshes channelRooms', async () => {
    const createSpy = vi.spyOn(api.games, 'createRoom').mockResolvedValue({
      roomId: 'room-new',
      version: '1.1.0',
      result: { ok: true },
    });
    const roomsSpy = vi.spyOn(api.games, 'channelRooms').mockResolvedValue({
      rooms: [{ ...sampleRoom, roomId: 'room-new', version: '1.1.0' }],
    });

    const store = useGameStore.getState();
    store.bind(makeTarget(), true);

    const created = await store.createAndJoinRoom('juno', { mode: 'classic' });
    expect(created).toEqual({ roomId: 'room-new', version: '1.1.0' });
    expect(createSpy).toHaveBeenCalledWith('ch-1', 'juno', { mode: 'classic' });
    expect(roomsSpy).toHaveBeenCalledWith('ch-1');

    const state = useGameStore.getState();
    expect(state.joinedRoom).toEqual({ gameId: 'juno', version: '1.1.0', roomId: 'room-new' });
    expect(state.focused).toBe(true);
    expect(state.channelRooms).toHaveLength(1);
    expect(state.channelRooms[0]?.roomId).toBe('room-new');
  });

  it('clears room and available state on channel, account, or origin switch', async () => {
    vi.spyOn(api.games, 'available').mockResolvedValue({ games: [sampleGame] });
    vi.spyOn(api.games, 'channelRooms').mockResolvedValue({ rooms: [sampleRoom] });

    const store = useGameStore.getState();
    store.bind(makeTarget(), true);
    await store.loadAvailableGames('sp-1');
    await store.loadChannelRooms('ch-1');
    store.joinRoom({ gameId: 'juno', version: '1.0.0', roomId: 'room-1' });
    store.presentView(Symbol('view'));

    // Switching voice channel clears joinedRoom, channelRooms, focused, presentedViews
    store.bind(makeTarget({ channelId: 'ch-2' }), true);
    let state = useGameStore.getState();
    expect(state.joinedRoom).toBeNull();
    expect(state.focused).toBe(false);
    expect(state.channelRooms).toEqual([]);
    expect(state.presentedViews.size).toBe(0);

    // Switching account clears availableGames too
    store.bind(makeTarget({ userId: 'user-2', channelId: 'ch-2' }), true);
    state = useGameStore.getState();
    expect(state.availableGames).toEqual([]);
    expect(state.joinedRoom).toBeNull();

    // Mismatched origin is rejected (treated as null target)
    store.bind(makeTarget({ origin: 'https://other.example.com' }), true);
    expect(useGameStore.getState().target).toBeNull();
  });

  it('handles WS game_updated and space_games_updated for the bound target only', async () => {
    const roomsSpy = vi.spyOn(api.games, 'channelRooms').mockResolvedValue({ rooms: [sampleRoom] });
    const availSpy = vi.spyOn(api.games, 'available').mockResolvedValue({ games: [sampleGame] });

    const store = useGameStore.getState();
    store.bind(makeTarget(), true);

    // Unrelated channel is ignored
    store.onWsGameUpdated('ch-other', 'juno', 'room-9', true);
    expect(useGameStore.getState().invalidatedSeq).toBe(0);
    expect(roomsSpy).not.toHaveBeenCalled();

    // Matching channel increments seq and reloads rooms when roomListChanged is true
    store.onWsGameUpdated('ch-1', 'juno', 'room-1', true);
    expect(useGameStore.getState().invalidatedSeq).toBe(1);
    expect(useGameStore.getState().lastInvalidated).toEqual({
      channelId: 'ch-1',
      gameId: 'juno',
      roomId: 'room-1',
    });
    expect(roomsSpy).toHaveBeenCalledWith('ch-1');

    // Space games updated reloads available games only for matching space
    store.onWsSpaceGamesUpdated('sp-other');
    expect(availSpy).not.toHaveBeenCalled();
    store.onWsSpaceGamesUpdated('sp-1');
    expect(availSpy).toHaveBeenCalledWith('sp-1');
  });

  describe('requestRoom', () => {
    const request = { channelId: 'ch-1', gameId: 'juno', roomId: 'room-1' };

    it('waits for the voice connection and then enters with the version of the room list', async () => {
      const list = vi.spyOn(api.games, 'channelRooms').mockResolvedValue({ rooms: [sampleRoom] });
      const store = useGameStore.getState();
      store.setSupported(true);
      store.requestRoom(request);
      store.bind(makeTarget(), false);
      expect(list).not.toHaveBeenCalled();

      store.bind(makeTarget(), true);
      await vi.waitFor(() => expect(useGameStore.getState().joinedRoom).toEqual({
        gameId: 'juno', roomId: 'room-1', version: '1.0.0',
      }));
      expect(useGameStore.getState()).toMatchObject({ focused: true, requestedRoom: null });
    });

    it('enters at once when already connected, also from another room', async () => {
      vi.spyOn(api.games, 'channelRooms').mockResolvedValue({ rooms: [sampleRoom] });
      const store = useGameStore.getState();
      store.setSupported(true);
      store.bind(makeTarget(), true);
      store.joinRoom({ gameId: 'jolf', roomId: 'other', version: '2.0.0' });
      store.requestRoom(request);
      await vi.waitFor(() => expect(useGameStore.getState().joinedRoom?.roomId).toBe('room-1'));
    });

    it('says so instead of opening a room that ended meanwhile', async () => {
      vi.spyOn(api.games, 'channelRooms').mockResolvedValue({ rooms: [] });
      const addToast = vi.fn();
      useUIStore.setState({ addToast });
      const store = useGameStore.getState();
      store.setSupported(true);
      store.bind(makeTarget(), true);
      store.requestRoom(request);
      await vi.waitFor(() => expect(addToast).toHaveBeenCalledWith('That game room no longer exists.', 'info'));
      expect(useGameStore.getState()).toMatchObject({ joinedRoom: null, requestedRoom: null });
    });

    it('asks again while the server has not seated this client yet, then gives up', async () => {
      vi.useFakeTimers();
      try {
        const list = vi.spyOn(api.games, 'channelRooms').mockRejectedValueOnce(new Error('403'))
          .mockResolvedValueOnce({ rooms: [sampleRoom] });
        const store = useGameStore.getState();
        store.setSupported(true);
        store.bind(makeTarget(), true);
        store.requestRoom(request);
        await vi.advanceTimersByTimeAsync(600);
        expect(useGameStore.getState().joinedRoom?.roomId).toBe('room-1');

        store.leaveRoom();
        list.mockRejectedValue(new Error('403'));
        store.requestRoom({ ...request, roomId: 'room-2' });
        await vi.advanceTimersByTimeAsync(10_000);
        expect(useGameStore.getState()).toMatchObject({ joinedRoom: null, requestedRoom: null });
      } finally {
        vi.useRealTimers();
      }
    });

    it('is dropped when voice ends up in another channel or nowhere', () => {
      const store = useGameStore.getState();
      store.setSupported(true);
      store.requestRoom(request);
      store.bind(makeTarget({ channelId: 'ch-2' }), false);
      expect(useGameStore.getState().requestedRoom).toBeNull();

      store.bind(makeTarget(), false);
      store.requestRoom(request);
      store.bind(null, false);
      expect(useGameStore.getState().requestedRoom).toBeNull();
    });
  });
});
