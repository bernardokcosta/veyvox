import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { act, cleanup, render, screen, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { MemoryRouter, useLocation } from 'react-router-dom';
import type { AvailableGameInfo, GameRoomSummary } from '@veyvox/shared/src/games';
import { GamesButton } from './GamesButton';
import { GamesPicker } from './GamesPicker';
import { VoiceControlBar } from '../voice/VoiceControlBar';
import { useGameStore } from '../../stores/gameStore';
import { useUIStore } from '../../stores/uiStore';
import { useVoiceStore } from '../../stores/voiceStore';
import { useAuthStore } from '../../stores/authStore';
import { useSpaceStore } from '../../stores/spaceStore';

vi.mock('../../audio/AudioManager', () => ({ AudioManager: { getInstance: () => ({}) } }));
vi.mock('../voice/ScreenShareSettingsPopover', () => ({ ScreenShareSettingsPopover: () => null }));
vi.mock('../../utils/voiceActions', () => ({
  handleMuteAction: vi.fn(),
  handleDeafenAction: vi.fn(),
  handleCameraAction: vi.fn(),
  handleScreenShareAction: vi.fn(),
  handleDisconnectAction: vi.fn(),
}));

const target = {
  userId: 'account',
  channelId: 'voice',
  spaceId: 'space',
  origin: window.location.origin,
};

const sampleGames: AvailableGameInfo[] = [
  {
    id: 'juno',
    name: 'Juno',
    version: '1.0.0',
    description: 'Fast-paced card game for friends in voice.',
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
    version: '1.2.0',
    description: 'Two-player strategy board game.',
    author: 'Community',
    minPlayers: 2,
    maxPlayers: 2,
    capabilities: { ranking: true },
    iconUrl: '/api/games/chess/icon',
    coverUrl: '/api/games/chess/cover',
  },
];

const existingJunoRoom: GameRoomSummary = {
  roomId: 'room-abc',
  gameId: 'juno',
  version: '1.0.0',
  phase: 'lobby',
  playerCount: 3,
  maxPlayers: 6,
  hostId: 'host-1',
  hostName: 'Grace',
};

const createAndJoinRoom = vi.fn(async (gameId: string) => {
  const version = sampleGames.find((g) => g.id === gameId)?.version ?? '1.0.0';
  const roomId = `created-${gameId}`;
  useGameStore.setState({
    joinedRoom: { gameId, version, roomId },
    focused: true,
  });
  return { roomId, version };
});

const originalCreateAndJoinRoom = useGameStore.getState().createAndJoinRoom;

beforeEach(() => {
  vi.clearAllMocks();
  useGameStore.getState().reset();
  useGameStore.getState().setSupported(true);
  useGameStore.getState().bind(target, true);
  useGameStore.setState({
    availableGames: sampleGames,
    channelRooms: [],
    createAndJoinRoom,
  });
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
    currentVoiceChannelId: 'voice',
    activeDmCall: null,
    isLiveKitConnected: true,
    voiceConnectionStatus: 'connected',
    focusedParticipantId: 'camera',
    isMuted: false,
    isDeafened: false,
    isCameraOn: false,
    isScreenSharing: false,
    spaceMutedUserIds: new Set(),
    spaceDeafenedUserIds: new Set(),
  });
  useSpaceStore.setState({
    spaceChannelIndex: new Map([['voice', { spaceId: 'space', type: 'voice' }]]),
  });
  useUIStore.setState({
    activeModal: null,
    modalData: {},
    isMobile: false,
    mobileStack: [],
    voiceFullscreen: false,
  });
});

afterEach(() => {
  cleanup();
  useGameStore.setState({ createAndJoinRoom: originalCreateAndJoinRoom });
});

function Route() {
  return <output data-testid="route">{useLocation().pathname}</output>;
}

function mount(withCallBar = false) {
  return render(
    <MemoryRouter initialEntries={['/channels/another/text']}>
      {withCallBar ? <VoiceControlBar /> : <GamesButton />}
      <GamesPicker />
      <Route />
    </MemoryRouter>,
  );
}

describe('GamesPicker', () => {
  it('renders enabled games as rich cards and never renders legacy Jolf/Juns/Jace placeholders', async () => {
    mount();
    await userEvent.click(screen.getByRole('button', { name: 'Games' }));
    const dialog = screen.getByRole('dialog', { name: 'Games' });

    expect(within(dialog).getByText('Juno')).toBeInTheDocument();
    expect(within(dialog).getByText('Fast-paced card game for friends in voice.')).toBeInTheDocument();
    expect(within(dialog).getByText('Blitz Chess')).toBeInTheDocument();
    expect(within(dialog).getByText('Two-player strategy board game.')).toBeInTheDocument();

    for (const legacy of ['Jolf', 'Juns', 'Jace', 'Coming soon']) {
      expect(within(dialog).queryByText(legacy)).not.toBeInTheDocument();
    }

    expect(createAndJoinRoom).not.toHaveBeenCalled();
    await userEvent.click(within(dialog).getByRole('button', { name: 'Close' }));
    expect(screen.queryByRole('dialog')).not.toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Games' })).toHaveFocus();
  });

  it('shows a clean empty state when no games are enabled in this space', async () => {
    useGameStore.setState({ availableGames: [] });
    mount();
    await userEvent.click(screen.getByRole('button', { name: 'Games' }));
    const dialog = screen.getByRole('dialog', { name: 'Games' });
    expect(within(dialog).getByText(/No games available/i)).toBeInTheDocument();
    expect(within(dialog).getByText(/Space Settings/i)).toBeInTheDocument();
  });

  it('immediately creates and joins a room when no active rooms exist for the chosen game', async () => {
    mount();
    await userEvent.click(screen.getByRole('button', { name: 'Games' }));
    await userEvent.click(screen.getByRole('button', { name: /Juno/i }));

    expect(createAndJoinRoom).toHaveBeenCalledWith('juno');
    expect(screen.getByTestId('route')).toHaveTextContent('/channels/space/voice');
    expect(useGameStore.getState().joinedRoom).toEqual({
      gameId: 'juno',
      version: '1.0.0',
      roomId: 'created-juno',
    });
    expect(useGameStore.getState().focused).toBe(true);
    expect(useVoiceStore.getState().focusedParticipantId).toBeNull();
    expect(screen.queryByRole('dialog')).not.toBeInTheDocument();
  });

  it('offers existing rooms and a create-new-room action when active rooms exist for the chosen game', async () => {
    useGameStore.setState({ channelRooms: [existingJunoRoom] });
    mount();
    await userEvent.click(screen.getByRole('button', { name: 'Games' }));
    const dialog = screen.getByRole('dialog', { name: 'Games' });

    await userEvent.click(within(dialog).getByRole('button', { name: /Juno/i }));
    expect(createAndJoinRoom).not.toHaveBeenCalled();
    expect(within(dialog).getByText('Grace')).toBeInTheDocument();
    expect(within(dialog).getByRole('button', { name: /Join game room/i })).toBeInTheDocument();
    expect(within(dialog).getByRole('button', { name: /Create new room/i })).toBeInTheDocument();

    // Joining existing room navigates and focuses without creating a new room
    await userEvent.click(within(dialog).getByRole('button', { name: /Join game room/i }));
    expect(createAndJoinRoom).not.toHaveBeenCalled();
    expect(useGameStore.getState().joinedRoom).toEqual({
      gameId: 'juno',
      version: '1.0.0',
      roomId: 'room-abc',
    });
    expect(useGameStore.getState().focused).toBe(true);
    expect(screen.getByTestId('route')).toHaveTextContent('/channels/space/voice');
    expect(screen.queryByRole('dialog')).not.toBeInTheDocument();
  });

  it('allows creating a new room from the room selector view', async () => {
    useGameStore.setState({ channelRooms: [existingJunoRoom] });
    mount();
    await userEvent.click(screen.getByRole('button', { name: 'Games' }));
    const dialog = screen.getByRole('dialog', { name: 'Games' });

    await userEvent.click(within(dialog).getByRole('button', { name: /Juno/i }));
    await userEvent.click(within(dialog).getByRole('button', { name: /Create new room/i }));

    expect(createAndJoinRoom).toHaveBeenCalledWith('juno');
    expect(useGameStore.getState().joinedRoom?.roomId).toBe('created-juno');
    expect(screen.queryByRole('dialog')).not.toBeInTheDocument();
  });

  it.each(['room', 'account', 'origin', 'connection'] as const)(
    'dismisses the picker when %s changes',
    async (reason) => {
      mount();
      await userEvent.click(screen.getByRole('button', { name: 'Games' }));
      act(() => {
        if (reason === 'room') useVoiceStore.setState({ currentVoiceChannelId: 'elsewhere' });
        if (reason === 'account') useAuthStore.setState({ user: null });
        if (reason === 'origin') {
          useGameStore.getState().bind({ ...target, origin: 'https://previous.test' }, true);
        }
        if (reason === 'connection') useGameStore.getState().bind(target, false);
      });
      expect(await screen.findByTestId('route')).toHaveTextContent('/channels/another/text');
      expect(screen.queryByRole('dialog')).not.toBeInTheDocument();
      expect(createAndJoinRoom).not.toHaveBeenCalled();
    },
  );

  it('contains Tab focus and closes with Escape without exiting voice fullscreen', async () => {
    useUIStore.setState({ voiceFullscreen: true });
    mount(true);
    await userEvent.click(screen.getByRole('button', { name: 'Games' }));
    const close = screen.getByRole('button', { name: 'Close' });
    const chess = screen.getByRole('button', { name: /Blitz Chess/i });
    expect(close).toHaveFocus();
    await userEvent.tab({ shift: true });
    expect(chess).toHaveFocus();
    await userEvent.tab();
    expect(close).toHaveFocus();
    await userEvent.keyboard('{Escape}');
    expect(screen.queryByRole('dialog')).not.toBeInTheDocument();
    expect(useUIStore.getState().voiceFullscreen).toBe(true);
  });

  it('pushes mobile voice-full screen without duplicating its stack entry', async () => {
    useUIStore.setState({ isMobile: true, mobileStack: [{ screen: 'channel-chat' }] });
    mount();
    await userEvent.click(screen.getByRole('button', { name: 'Games' }));
    await userEvent.click(screen.getByRole('button', { name: /Juno/i }));
    expect(useUIStore.getState().mobileStack.map((entry) => entry.screen)).toEqual([
      'channel-chat',
      'voice-full',
    ]);

    await userEvent.click(screen.getByRole('button', { name: 'Games' }));
    await userEvent.click(screen.getByRole('button', { name: /Blitz Chess/i }));
    expect(useUIStore.getState().mobileStack).toHaveLength(2);
  });
});
