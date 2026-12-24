import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { act, fireEvent, render, screen } from '@testing-library/react';
import { VoiceChannel } from './VoiceChannel';
import { useAuthStore } from '../../stores/authStore';
import { useSpaceStore } from '../../stores/spaceStore';
import { useVoiceStore } from '../../stores/voiceStore';
import { useContextMenuStore } from '../../stores/contextMenuStore';
import type { MemberWithUser } from '@veyvox/shared';
import { setLocalMute } from '../../utils/voiceLocalKeys';
import i18n, { setLanguage } from '../../i18n';

vi.mock('../../audio/AudioManager', () => ({
  AudioManager: { getInstance: () => ({}) },
}));

function participant(userId: string, username: string, isLocal: boolean) {
  return {
    identity: `${userId}:${username}`,
    userId,
    username,
    isMuted: false,
    isDeafened: false,
    isCameraOn: false,
    isScreenSharing: false,
    isLocal,
    audioTrack: null,
    videoTrack: null,
    screenTrack: null,
    screenAudioTrack: null,
    lkVideoTrack: null,
    lkScreenTrack: null,
    cachedUser: null,
  } as any;
}

beforeEach(() => {
  useAuthStore.setState({ user: { id: '1', username: 'ada' } } as any);
  useSpaceStore.setState({
    members: [
      { userId: '1', user: { id: '1', username: 'ada', displayName: 'Ada', avatar: null }, roles: [] },
      { userId: '2', user: { id: '2', username: 'bob', displayName: 'Bob', avatar: null }, roles: [] },
    ],
    channelToSpaceMap: new Map([['voice-1', 'space-1']]),
  } as any);
  useVoiceStore.setState({
    currentVoiceChannelId: 'voice-1',
    isLiveKitConnected: true,
    voiceConnectionStatus: 'connected',
    participants: [participant('1', 'ada', true), participant('2', 'bob', false)],
    voiceUsers: new Map([['voice-1', ['1', '2']]]),
    voiceChannelElapsedSeconds: new Map(),
    voiceUserStates: new Map(),
    connectionQuality: 'good',
    connectionQualities: new Map(),
    spaceMutedUserIds: new Set(),
    spaceDeafenedUserIds: new Set(),
    permissionMutedUserIds: new Set(),
    participantMutes: new Map(),
    unwatchedCameras: new Set(),
    speakingUserIds: new Set(),
  });
});

afterEach(() => {
  vi.useRealTimers();
});

function renderChannel(canManage = false, onSettingsClick = () => {}) {
  return render(
    <VoiceChannel
      channelId="voice-1"
      channelName="Voice"
      onClick={() => {}}
      canManage={canManage}
      onSettingsClick={onSettingsClick}
    />,
  );
}

describe('VoiceChannel connection diagnostics', () => {
  it('attributes a poor remote connection to that participant', () => {
    useVoiceStore.setState({
      connectionQualities: new Map([['2:bob', 'poor']]),
    });

    renderChannel();

    expect(screen.getByLabelText('Bob has an unstable connection')).toBeInTheDocument();
  });

  it('shows a voice-server reconnect warning on the local participant', () => {
    useVoiceStore.setState({ voiceConnectionStatus: 'reconnecting' });

    renderChannel();

    expect(screen.getByLabelText('Connection to the voice server was interrupted — reconnecting…')).toBeInTheDocument();
  });
});

describe('VoiceChannel game indicator', () => {
  const flags = { isMuted: false, isDeafened: false, isCameraOn: false, isScreenSharing: false };
  const game = { gameId: 'juno', roomId: 'room-1', name: 'Juno' };

  it('appears and disappears live, for others and for the signed-in user', () => {
    renderChannel();
    expect(screen.queryByTitle('Playing Juno')).toBeNull();

    act(() => useVoiceStore.getState().setVoiceUserStatus('2', { ...flags, game }));
    expect(screen.getByRole('button', { name: 'Bob, Playing Juno' })).toContainElement(screen.getByTitle('Playing Juno'));
    act(() => useVoiceStore.getState().setVoiceUserStatus('1', { ...flags, game }));
    expect(screen.getAllByTitle('Playing Juno')).toHaveLength(2);

    act(() => {
      useVoiceStore.getState().setVoiceUserStatus('1', flags);
      useVoiceStore.getState().setVoiceUserStatus('2', flags);
    });
    expect(screen.queryByTitle('Playing Juno')).toBeNull();
    expect(screen.getByRole('button', { name: 'Bob' })).toBeInTheDocument();
  });

  it('stays behind when a moderator moves the player', () => {
    act(() => useVoiceStore.getState().setVoiceUserStatus('2', { ...flags, game }));
    act(() => useVoiceStore.getState().moveVoiceUser({
      type: 'voice_roster_move', spaceId: 'space-1', userId: '2',
      oldChannelId: 'voice-1', newChannelId: 'voice-2', channelElapsedSeconds: 0, permissionMuted: false,
    }));
    render(<VoiceChannel channelId="voice-2" channelName="Destination" onClick={() => {}} />);
    expect(screen.getByRole('button', { name: 'Bob' })).toBeInTheDocument();
  });
});

describe('VoiceChannel occupancy timer', () => {
  it('moves a member on the roster before the previous LiveKit room drops their participant', () => {
    const { container } = render(<>
      <VoiceChannel channelId="voice-1" channelName="Source" onClick={() => {}} />
      <VoiceChannel channelId="voice-2" channelName="Destination" onClick={() => {}} />
    </>);
    const bob = '[data-voice-user-row="2"]';
    expect(container.querySelectorAll(bob)).toHaveLength(1);
    act(() => useVoiceStore.getState().moveVoiceUser({
      type: 'voice_roster_move', spaceId: 'space-1', userId: '2',
      oldChannelId: 'voice-1', newChannelId: 'voice-2', channelElapsedSeconds: 0, permissionMuted: true,
    }));
    expect(useVoiceStore.getState().participants.some(({ userId }) => userId === '2')).toBe(true);
    const rows = container.querySelectorAll(bob);
    expect(rows).toHaveLength(1);
    expect(rows[0]?.parentElement?.previousElementSibling).toHaveTextContent('Destination');
  });

  it('shows and updates the server-authoritative channel duration even when viewing another channel', () => {
    vi.useFakeTimers();
    vi.setSystemTime(new Date('2038-01-19T03:14:07Z'));
    useVoiceStore.setState({
      currentVoiceChannelId: 'voice-2',
      voiceChannelElapsedSeconds: new Map([['voice-1', {
        elapsedSeconds: 65,
        observedAt: Date.now(),
      }]]),
    });

    renderChannel();

    expect(screen.getByTestId('voice-channel-timer')).toHaveTextContent('01:05');
    act(() => {
      vi.advanceTimersByTime(1_000);
    });
    expect(screen.getByTestId('voice-channel-timer')).toHaveTextContent('01:06');
  });

  it('clears the server duration only when the channel becomes empty', () => {
    const observation = { elapsedSeconds: 65, observedAt: Date.now() };
    useVoiceStore.setState({ voiceChannelElapsedSeconds: new Map([['voice-1', observation]]) });

    useVoiceStore.getState().removeVoiceUser('voice-1', '2');
    expect(useVoiceStore.getState().voiceChannelElapsedSeconds.get('voice-1')).toBe(observation);

    useVoiceStore.getState().removeVoiceUser('voice-1', '1');
    expect(useVoiceStore.getState().voiceChannelElapsedSeconds.has('voice-1')).toBe(false);
  });

  it('overlays channel settings without reserving space beside the timer', () => {
    useVoiceStore.setState({
      voiceChannelElapsedSeconds: new Map([['voice-1', {
        elapsedSeconds: 0,
        observedAt: Date.now(),
      }]]),
    });

    renderChannel(true);

    expect(screen.getByTestId('voice-channel-timer')).not.toHaveClass('group-hover:opacity-0');
    expect(screen.getByTestId('voice-channel-settings')).toHaveClass(
      'absolute',
      'right-full',
      'mr-1',
      'pointer-events-none',
      'group-hover:pointer-events-auto',
    );
  });

  it('opens channel settings without also activating the channel row', () => {
    const onSettingsClick = vi.fn();
    const onClick = vi.fn();
    render(
      <VoiceChannel
        channelId="voice-1"
        channelName="Voice"
        onClick={onClick}
        canManage
        onSettingsClick={onSettingsClick}
      />,
    );

    fireEvent.click(screen.getByTestId('voice-channel-settings'));

    expect(onSettingsClick).toHaveBeenCalledOnce();
    expect(onClick).not.toHaveBeenCalled();
  });

  it('keeps the ticking duration out of the accessible name of the channel row', () => {
    useVoiceStore.setState({
      voiceChannelElapsedSeconds: new Map([['voice-1', {
        elapsedSeconds: 65,
        observedAt: Date.now(),
      }]]),
    });

    renderChannel(true);

    expect(screen.getByTestId('voice-channel-timer')).toHaveAttribute('aria-hidden', 'true');
    expect(screen.getByRole('button', { name: 'Voice' })).toBeInTheDocument();
  });
});

describe('VoiceChannel own row', () => {
  it('uses the translated local-mute label without changing target identity', async () => {
    await setLanguage('pt');
    const open = vi.fn();
    useContextMenuStore.setState({ open });
    try {
      renderWithDrag();
      fireEvent.contextMenu(rowOf('Bob'));
      const items = open.mock.calls[0]![1] as Array<{ key: string; label?: string }>;
      expect(items.find(item => item.key === 'mute-user')?.label).toBe(i18n.t('voice:participantMenu.muteUser'));
      expect(open).toHaveBeenCalledTimes(1);
    } finally { await act(async () => setLanguage('en')); }
  });
  const dragHandlers = () => ({ draggable: true, isBeingDragged: false, onDragStart: () => {}, onDragEnd: () => {} });

  function renderWithDrag() {
    return render(
      <VoiceChannel channelId="voice-1" channelName="Voice" onClick={() => {}} voiceUserHandlers={dragHandlers} />,
    );
  }

  function rowOf(name: string): HTMLElement {
    return screen.getByText(name).closest('[draggable]') as HTMLElement;
  }

  it('uses the current native account ID even for a retained handle containing @', () => {
    useAuthStore.setState({ user: { id: 'o-7', username: 'ada@nova' } as never });
    useSpaceStore.setState({
      members: [
        { spaceId: 'space-1', userId: 'o-7', user: { id: 'o-7', username: 'ada@nova', displayName: 'Ada', avatar: null }, roles: [] },
        { spaceId: 'space-1', userId: '1', user: { id: '1', username: 'cleo', displayName: 'Cleo', avatar: null }, roles: [] },
      ] as unknown as MemberWithUser[],
    });
    useVoiceStore.setState({
      participants: [participant('o-7', 'ada', true), participant('1', 'cleo', false)],
      voiceUsers: new Map([['voice-1', ['o-7', '1']]]),
    });
    const open = vi.fn();
    useContextMenuStore.setState({ open });
    renderWithDrag();

    expect(rowOf('Ada')).toHaveAttribute('draggable', 'false');
    expect(rowOf('Cleo')).toHaveAttribute('draggable', 'true');
    fireEvent.contextMenu(rowOf('Ada'));
    expect(open).not.toHaveBeenCalled();
    fireEvent.contextMenu(rowOf('Cleo'));
    expect(open).toHaveBeenCalledTimes(1);
  });

  it("is the session row's on the page instance", () => {
    const open = vi.fn();
    useContextMenuStore.setState({ open });
    renderWithDrag();

    expect(rowOf('Ada')).toHaveAttribute('draggable', 'false');
    expect(rowOf('Bob')).toHaveAttribute('draggable', 'true');
    fireEvent.contextMenu(rowOf('Ada'));
    expect(open).not.toHaveBeenCalled();
  });
});

describe('VoiceChannel local mute of a bot seat', () => {
  it('a bot muted by the listener in one channel shows as muted there only', () => {
    const members = [
      { userId: '1', user: { id: '1', username: 'ada', displayName: 'Ada', avatar: null }, roles: [] },
      { userId: '2', user: { id: '2', username: 'echo_bot', displayName: 'Echo_bot', avatar: null, isBot: true }, roles: [] },
    ] as unknown as MemberWithUser[];
    useSpaceStore.setState({
      members,
      channelToSpaceMap: new Map([['voice-1', 'space-1'], ['voice-2', 'space-1']]),
    });
    useVoiceStore.setState({
      currentVoiceChannelId: null,
      isLiveKitConnected: false,
      participants: [],
      voiceUsers: new Map([['voice-1', ['2']], ['voice-2', ['2']]]),
    });

    setLocalMute('2', 'voice-1', true);

    const first = renderChannel();
    expect(screen.getByTitle('Locally Muted')).toBeInTheDocument();
    first.unmount();

    render(<VoiceChannel channelId="voice-2" channelName="Other" onClick={() => {}} canManage={false} onSettingsClick={() => {}} />);
    expect(screen.queryByTitle('Locally Muted')).toBeNull();
  });
});

describe('VoiceChannel bot rows', () => {
  it('marks a bot in the channel with the bot badge and a person without it', () => {
    const members = [
      { userId: '1', user: { id: '1', username: 'ada', displayName: 'Ada', avatar: null }, roles: [] },
      { userId: '2', user: { id: '2', username: 'echo_bot', displayName: 'Echo_bot', avatar: null, isBot: true }, roles: [] },
    ] as unknown as MemberWithUser[];
    useSpaceStore.setState({ members, channelToSpaceMap: new Map([['voice-1', 'space-1']]) });
    useVoiceStore.setState({
      currentVoiceChannelId: null,
      isLiveKitConnected: false,
      participants: [],
      voiceUsers: new Map([['voice-1', ['1', '2']]]),
    });

    renderChannel();

    expect(screen.getAllByText('BOT')).toHaveLength(1);
    expect(screen.getByText('Echo_bot').parentElement).toHaveTextContent('BOT');
    expect(screen.getByText('Ada').parentElement).not.toHaveTextContent('BOT');
  });
});
