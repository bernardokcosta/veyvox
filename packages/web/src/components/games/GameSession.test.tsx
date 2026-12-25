import { Profiler } from 'react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { act, cleanup, render, screen } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import type { AvailableGameInfo, GameRoomSummary } from '@veyvox/shared/src/games';
import { GameSession } from './GameSession';
import { useGamePresentationStore } from './gamePresentation';
import { useGameStageAnchor } from './gameStageAnchor';
import { VoiceGrid } from '../voice/VoiceGrid';
import { useGameStore } from '../../stores/gameStore';
import { useAuthStore } from '../../stores/authStore';
import { useVoiceStore } from '../../stores/voiceStore';
import { useSpaceStore } from '../../stores/spaceStore';
import { useUIStore } from '../../stores/uiStore';
import { api } from '../../api/client';

const wsSend = vi.hoisted(() => vi.fn());
vi.mock('../../hooks/useLiveKit', async (original) => ({
  ...await original<typeof import('../../hooks/useLiveKit')>(),
  getActiveRoom: () => null,
}));
vi.mock('../../hooks/useWebSocket', () => ({ wsSend }));

vi.mock('../../audio/AudioManager', () => ({
  AudioManager: {
    getInstance: () => ({
      playExternalSfx: vi.fn(),
      playExternalMusic: vi.fn(),
      pauseExternalMusic: vi.fn(),
      setExternalMusicVolume: vi.fn(),
      stopExternalMusic: vi.fn(),
    }),
  },
}));

vi.mock('../../hooks/useGridLayout', () => ({
  useGridLayout: (count: number) => ({
    cols: Math.max(1, count),
    tileWidth: 320,
    tileHeight: 200,
    ref: { current: null },
  }),
}));

vi.mock('../../hooks/useTrackStats', () => ({
  useTrackStats: () => null,
}));

const availableGames: AvailableGameInfo[] = [
  {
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
  },
  {
    id: 'chess',
    name: 'Blitz Chess',
    version: '1.1.0',
    description: 'Board game',
    author: 'Community',
    minPlayers: 2,
    maxPlayers: 2,
    capabilities: { ranking: true },
    iconUrl: '/api/games/chess/icon',
    coverUrl: '/api/games/chess/cover',
  },
];

const twoRooms: GameRoomSummary[] = [
  {
    roomId: 'juno-1',
    gameId: 'juno',
    version: '1.0.0',
    phase: 'lobby',
    playerCount: 2,
    maxPlayers: 6,
    hostId: 'u2',
    hostName: 'Grace',
  },
  {
    roomId: 'chess-1',
    gameId: 'chess',
    version: '1.1.0',
    phase: 'playing',
    playerCount: 2,
    maxPlayers: 2,
    hostId: 'u3',
    hostName: 'Linus',
  },
];

beforeEach(() => {
  vi.clearAllMocks();
  vi.spyOn(api.games, 'available').mockResolvedValue({ games: availableGames });
  vi.spyOn(api.games, 'channelRooms').mockResolvedValue({ rooms: twoRooms });

  useGameStore.getState().reset();
  useGameStore.getState().setSupported(true);
  useAuthStore.setState({
    user: {
      id: 'account',
      username: 'ada',
      displayName: 'Ada',
      avatar: null,
      banner: null,
      accentColor: null,
      avatarColor: null,
      bio: null,
      status: 'online',
      customStatus: null,
      isAdmin: false,
      createdAt: 1,
    },
  });
  useVoiceStore.setState({
    currentVoiceChannelId: 'voice-1',
    activeDmCall: null,
    isLiveKitConnected: true,
    voiceConnectionStatus: 'connected',
    focusedParticipantId: null,
    participants: [],
    watchingStreams: new Set(),
    unwatchedCameras: new Set(),
    hideNonVideoParticipants: false,
    isDeafened: false,
    spaceDeafenedUserIds: new Set(),
  });
  useSpaceStore.setState({
    spaceChannelIndex: new Map([['voice-1', { spaceId: 'space-1', type: 'voice' }]]),
  });
  useUIStore.setState({
    activeModal: null,
    modalData: {},
    isMobile: false,
    mobileStack: [],
    voiceChatOpen: false,
  });
});

afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
});

describe('GameSession, GameTile, and GameStage', () => {
  it('tells everyone who sees the channel when this client enters, changes and leaves a room', () => {
    render(<GameSession />);
    const sent = () => wsSend.mock.calls.map(([event]) => event as { type: string; game?: unknown });
    expect(sent()).toEqual([]);

    act(() => useGameStore.getState().joinRoom({ gameId: 'juno', roomId: 'juno-1', version: '1.0.0' }));
    expect(sent().at(-1)).toMatchObject({ type: 'voice_status', game: { gameId: 'juno', roomId: 'juno-1' } });
    act(() => useGameStore.getState().setFocused(false));
    expect(sent()).toHaveLength(1);
    act(() => useGameStore.getState().joinRoom({ gameId: 'chess', roomId: 'chess-1', version: '1.1.0' }));
    expect(sent().at(-1)).toMatchObject({ game: { gameId: 'chess', roomId: 'chess-1' } });
    act(() => useGameStore.getState().leaveRoom());
    expect(sent()).toHaveLength(3);
    expect(sent().at(-1)).not.toHaveProperty('game');
  });

  it('keeps the same iframe through a voice reconnect and an automatic rejoin, for a minute at most', () => {
    vi.useFakeTimers();
    try {
      render(<GameSession />);
      act(() => useGameStore.getState().joinRoom({ gameId: 'juno', roomId: 'juno-1', version: '1.0.0' }));
      const iframe = document.querySelector('iframe');
      expect(iframe).not.toBeNull();

      act(() => useVoiceStore.setState({ isLiveKitConnected: false, voiceConnectionStatus: 'reconnecting' }));
      act(() => { vi.advanceTimersByTime(30_000); });
      act(() => useVoiceStore.setState({ voiceConnectionStatus: 'disconnected', voiceRejoinPending: true }));
      expect(document.querySelector('iframe')).toBe(iframe);
      act(() => useVoiceStore.setState({ isLiveKitConnected: true, voiceConnectionStatus: 'connected', voiceRejoinPending: false }));
      expect(document.querySelector('iframe')).toBe(iframe);
      expect(useGameStore.getState().joinedRoom?.roomId).toBe('juno-1');

      act(() => useVoiceStore.setState({ isLiveKitConnected: false, voiceConnectionStatus: 'reconnecting' }));
      act(() => { vi.advanceTimersByTime(59_000); });
      expect(document.querySelector('iframe')).toBe(iframe);
      act(() => { vi.advanceTimersByTime(1_100); });
      expect(document.querySelector('iframe')).toBeNull();
    } finally {
      vi.useRealTimers();
    }
  });

  it('is not rendered again by someone speaking, joining or muting', () => {
    const renders = vi.fn();
    render(<Profiler id="session" onRender={renders}><GameSession /></Profiler>);
    act(() => useGameStore.getState().joinRoom({ gameId: 'juno', roomId: 'juno-1', version: '1.0.0' }));
    renders.mockClear();
    act(() => useVoiceStore.setState({ speakingUserIds: new Set(['u2']), speakingParticipantIds: new Set(['u2:grace']) }));
    act(() => useVoiceStore.setState({ participants: [] }));
    act(() => useVoiceStore.setState({ voiceUserStates: new Map([['u2', { isMuted: true, isDeafened: false } as never]]) }));
    expect(renders).not.toHaveBeenCalled();
  });

  it('marks the page while the game is on screen, for what is drawn over it', () => {
    render(<><GameSession /><VoiceGrid participants={[]} /></>);
    const marked = () => 'gameOnScreen' in document.documentElement.dataset;
    expect(marked()).toBe(false);
    act(() => useGameStore.getState().joinRoom({ gameId: 'juno', roomId: 'juno-1', version: '1.0.0' }));
    expect(marked()).toBe(true);
    act(() => useGameStore.getState().setFocused(false));
    expect(marked()).toBe(false);
  });

  it('closes the game at once when the call ends for good or the channel changes', () => {
    render(<GameSession />);
    const enter = () => act(() => useGameStore.getState().joinRoom({ gameId: 'juno', roomId: 'juno-1', version: '1.0.0' }));
    enter();
    act(() => useVoiceStore.setState({ isLiveKitConnected: false, voiceConnectionStatus: 'disconnected' }));
    expect(document.querySelector('iframe')).toBeNull();
    act(() => useVoiceStore.setState({ isLiveKitConnected: true, voiceConnectionStatus: 'connected' }));
    expect(document.querySelector('iframe')).not.toBeNull();
    act(() => useVoiceStore.setState({ currentVoiceChannelId: null, voiceConnectionStatus: 'reconnecting' }));
    expect(document.querySelector('iframe')).toBeNull();
  });

  it('moves the same iframe into the call in fullscreen and back, and leaves a game in fullscreen alone', () => {
    const stage = document.body.appendChild(document.createElement('div'));
    const setFullscreen = (element: Element | null) => act(() => {
      Object.defineProperty(document, 'fullscreenElement', { configurable: true, get: () => element });
      document.dispatchEvent(new Event('fullscreenchange'));
    });
    render(<GameSession />);
    act(() => useGameStore.getState().joinRoom({ gameId: 'juno', roomId: 'juno-1', version: '1.0.0' }));
    const iframe = document.querySelector('iframe')!;

    setFullscreen(stage);
    expect(stage.querySelector('iframe')).toBe(iframe);
    setFullscreen(iframe);
    expect(stage.querySelector('iframe')).toBe(iframe);
    setFullscreen(null);
    expect(document.querySelector('iframe')).toBe(iframe);
    expect(stage.querySelector('iframe')).toBeNull();
    Reflect.deleteProperty(document, 'fullscreenElement');
    stage.remove();
  });

  it('gives a game the whole phone screen when it asks, with the microphone and the way out over it', async () => {
    useUIStore.setState({ isMobile: true });
    render(<GameSession />);
    act(() => useGameStore.getState().joinRoom({ gameId: 'juno', roomId: 'juno-1', version: '1.0.0' }));
    act(() => useGameStageAnchor.setState({ mounted: true, rect: { top: 60, left: 8, width: 374, height: 500 } }));
    const iframe = document.querySelector('iframe');
    const container = screen.getByTestId('game-iframe-container');
    expect(container.style.top).toBe('60px');

    act(() => useGamePresentationStore.getState().request({ immersive: true, orientation: 'any', keepAwake: false }));
    expect(container.style).toMatchObject({ top: '0px', right: '0px', bottom: '0px', left: '0px', width: '', height: '' });
    expect(screen.getByRole('button', { name: 'Mute' })).toBeTruthy();

    await userEvent.click(screen.getByRole('button', { name: /call controls/i }));
    expect(container.style.top).toBe('60px');
    act(() => useGamePresentationStore.getState().suspend(false));
    expect(document.querySelector('iframe')).toBe(iframe);
    await userEvent.click(screen.getByRole('button', { name: /leave/i }));
    expect(document.querySelector('iframe')).toBeNull();
    act(() => useGameStageAnchor.setState({ mounted: false, rect: null }));
  });

  it('mounts zero iframes before the user explicitly joins and renders multiple simultaneous game tiles in VoiceGrid', async () => {
    render(
      <>
        <GameSession />
        <VoiceGrid participants={[]} />
      </>,
    );

    // Wait for rooms to load into the mosaic
    expect(await screen.findByText('Juno')).toBeInTheDocument();
    expect(screen.getByText('Blitz Chess')).toBeInTheDocument();

    // Explicit "Join game room" CTA shown for each active room
    const joinButtons = screen.getAllByRole('button', { name: /Join game room/i });
    expect(joinButtons).toHaveLength(2);

    // Zero iframes mounted while user has not joined any room
    expect(document.querySelectorAll('iframe')).toHaveLength(0);
  });

  it('mounts the sandboxed iframe on explicit Join, keeps it mounted when minimized, and unmounts on Leave without disconnecting voice', async () => {
    render(
      <>
        <GameSession />
        <VoiceGrid participants={[]} />
      </>,
    );

    expect(await screen.findByText('Juno')).toBeInTheDocument();
    const joinButtons = screen.getAllByRole('button', { name: /Join game room/i });
    await userEvent.click(joinButtons[0]!);

    // Joined and focused -> GameStage active, iframe mounted
    expect(useGameStore.getState().joinedRoom).toEqual({
      gameId: 'juno',
      version: '1.0.0',
      roomId: 'juno-1',
    });
    expect(useGameStore.getState().focused).toBe(true);
    expect(useGameStore.getState().presentedViews.size).toBeGreaterThan(0);

    const iframe = document.querySelector('iframe');
    expect(iframe).not.toBeNull();
    // Never `allow-same-origin`: the game is served from Veyvox's own origin.
    expect(iframe?.getAttribute('sandbox')).toBe('allow-scripts allow-pointer-lock');
    expect(iframe?.getAttribute('allow')).toBe('fullscreen; gamepad; autoplay');
    expect(iframe?.getAttribute('src')).toBe('/api/games/juno/v/1.0.0/assets/index.html?r=juno-1');

    // Minimize via bridge/store -> returns to mosaic without unmounting/reloading the iframe
    act(() => {
      useGameStore.getState().setFocused(false);
    });
    expect(useGameStore.getState().joinedRoom?.roomId).toBe('juno-1');
    expect(useGameStore.getState().focused).toBe(false);
    expect(document.querySelector('iframe')).toBe(iframe);

    // Mosaic now shows "Return to game" for the joined room
    const returnBtn = screen.getByRole('button', { name: /Return to game/i });
    await userEvent.click(returnBtn);
    expect(useGameStore.getState().focused).toBe(true);
    expect(document.querySelector('iframe')).toBe(iframe);

    // Leave room via bridge/store -> unmounts iframe & preserves voice call
    act(() => {
      useGameStore.getState().leaveRoom();
    });

    expect(useGameStore.getState().joinedRoom).toBeNull();
    expect(useGameStore.getState().focused).toBe(false);
    expect(document.querySelectorAll('iframe')).toHaveLength(0);
    expect(useVoiceStore.getState().currentVoiceChannelId).toBe('voice-1');
  });
});
