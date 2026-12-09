import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { cleanup, render, screen, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import type { AvailableGameInfo, GameRoomSummary } from '@veyvox/shared/src/games';
import { GameSession } from './GameSession';
import { VoiceGrid } from '../voice/VoiceGrid';
import { useGameStore } from '../../stores/gameStore';
import { useAuthStore } from '../../stores/authStore';
import { useVoiceStore } from '../../stores/voiceStore';
import { useSpaceStore } from '../../stores/spaceStore';
import { useUIStore } from '../../stores/uiStore';
import { api } from '../../api/client';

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
    expect(iframe?.getAttribute('sandbox')).toBe('allow-scripts');
    expect(iframe?.getAttribute('src')).toBe('/api/games/juno/v/1.0.0/assets/index.html');

    // Minimize -> returns to mosaic without unmounting/reloading the iframe
    await userEvent.click(screen.getByRole('button', { name: /Minimize/i }));
    expect(useGameStore.getState().joinedRoom?.roomId).toBe('juno-1');
    expect(useGameStore.getState().focused).toBe(false);
    expect(document.querySelector('iframe')).toBe(iframe);

    // Mosaic now shows "Return to game" for the joined room
    const returnBtn = screen.getByRole('button', { name: /Return to game/i });
    await userEvent.click(returnBtn);
    expect(useGameStore.getState().focused).toBe(true);
    expect(document.querySelector('iframe')).toBe(iframe);

    // Leave room -> confirmation modal -> confirm unmounts iframe & preserves voice call
    await userEvent.click(screen.getByRole('button', { name: /Leave room/i }));
    const confirmDialog = screen.getByRole('dialog');
    await userEvent.click(within(confirmDialog).getByRole('button', { name: /Leave room/i }));

    expect(useGameStore.getState().joinedRoom).toBeNull();
    expect(useGameStore.getState().focused).toBe(false);
    expect(document.querySelectorAll('iframe')).toHaveLength(0);
    expect(useVoiceStore.getState().currentVoiceChannelId).toBe('voice-1');
  });
});
