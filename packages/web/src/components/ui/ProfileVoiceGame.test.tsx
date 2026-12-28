import { beforeEach, describe, expect, it, vi } from 'vitest';
import { act, fireEvent, render, screen } from '@testing-library/react';
import { MemoryRouter, useLocation } from 'react-router-dom';
import type { VoiceGame } from '@veyvox/shared';
import { ProfileVoiceGame } from './ProfileVoiceGame';
import { useAuthStore } from '../../stores/authStore';
import { useGameStore } from '../../stores/gameStore';
import { useSpaceStore } from '../../stores/spaceStore';
import { useUIStore } from '../../stores/uiStore';
import { useVoiceStore } from '../../stores/voiceStore';
import { PermissionBits, permissionsToString } from '../../utils/permissions';
import { testUser } from '../../test/userFixtures';

vi.mock('../../audio/AudioManager', () => ({ AudioManager: { getInstance: () => ({
  setOutputDevice: vi.fn(), setVolume: vi.fn(), resumeContext: vi.fn().mockResolvedValue(undefined),
  clearInputDenial: vi.fn(), setInputDevice: vi.fn().mockResolvedValue(null),
}) } }));

const JUNO: VoiceGame = { gameId: 'juno', roomId: 'room-1', name: 'Juno' };
const FLAGS = { isMuted: false, isDeafened: false, isCameraOn: false, isScreenSharing: false };
const CONNECT = permissionsToString(PermissionBits.CONNECT | PermissionBits.VIEW_CHANNEL);
const TARGET = { userId: 'me', channelId: 'voice-1', spaceId: 'space-1', origin: window.location.origin };

const onAction = vi.fn();
const connectFn = vi.fn().mockResolvedValue(undefined);
function Path() {
  return <output data-testid="path">{useLocation().pathname}</output>;
}
const mount = (userId = 'bob') => render(
  <MemoryRouter><ProfileVoiceGame userId={userId} onAction={onAction} /><Path /></MemoryRouter>,
);
const join = () => screen.queryByRole('button', { name: 'Join game room' });

beforeEach(() => {
  vi.clearAllMocks();
  useAuthStore.setState({ user: testUser('me', 'Me') });
  useSpaceStore.getState().reset();
  useSpaceStore.setState({
    channelToSpaceMap: new Map([['voice-1', 'space-1'], ['voice-2', 'space-1']]),
    channelPermissions: new Map([['voice-1', CONNECT], ['voice-2', CONNECT]]),
  });
  useVoiceStore.setState({
    ...useVoiceStore.getInitialState(), connectFn,
    voiceUsers: new Map([['voice-1', ['bob']]]),
    voiceUserStates: new Map([['bob', { ...FLAGS, game: JUNO }]]),
  });
  useGameStore.getState().reset();
  useUIStore.setState({ isMobile: false, mobileStack: [] });
});

describe('ProfileVoiceGame', () => {
  it('names the game, and joins the call and asks for the room from outside voice', () => {
    mount();
    expect(screen.getByText('Playing Juno')).toBeInTheDocument();
    fireEvent.click(join()!);
    expect(onAction).toHaveBeenCalledOnce();
    expect(connectFn).toHaveBeenCalledWith('voice-1', false, { keepIntent: false, isSeated: false });
    expect(useVoiceStore.getState().currentVoiceChannelId).toBe('voice-1');
    expect(useGameStore.getState().requestedRoom).toEqual({ channelId: 'voice-1', gameId: 'juno', roomId: 'room-1' });
    expect(screen.getByTestId('path')).toHaveTextContent('/channels/space-1/voice-1');
  });

  it('does not reconnect when already live in that call', () => {
    useVoiceStore.setState({ currentVoiceChannelId: 'voice-1', voiceConnectionStatus: 'connected' });
    mount();
    fireEvent.click(join()!);
    expect(connectFn).not.toHaveBeenCalled();
    expect(useGameStore.getState().requestedRoom?.roomId).toBe('room-1');
  });

  it('offers the way back instead when the viewer is already in that room', () => {
    useVoiceStore.setState({ currentVoiceChannelId: 'voice-1', voiceConnectionStatus: 'connected' });
    useGameStore.setState({ target: TARGET, joinedRoom: { gameId: 'juno', roomId: 'room-1', version: '1.0.0' }, focused: false });
    mount();
    expect(join()).toBeNull();
    fireEvent.click(screen.getByRole('button', { name: 'Return to game' }));
    expect(useGameStore.getState()).toMatchObject({ focused: true, requestedRoom: null });
  });

  it('opens the call screen on a phone', () => {
    useUIStore.setState({ isMobile: true });
    mount();
    fireEvent.click(join()!);
    expect(useUIStore.getState().mobileStack.at(-1)?.screen).toBe('voice-full');
    expect(screen.getByTestId('path')).toHaveTextContent(/^\/$/);
  });

  it('cannot be used without CONNECT on the channel', () => {
    useSpaceStore.setState({ channelPermissions: new Map([['voice-1', permissionsToString(PermissionBits.VIEW_CHANNEL)]]) });
    mount();
    expect(join()).toBeDisabled();
    fireEvent.click(join()!);
    expect(connectFn).not.toHaveBeenCalled();
    expect(useGameStore.getState().requestedRoom).toBeNull();
  });

  it('shows nothing for the signed-in user', () => {
    useVoiceStore.setState({
      voiceUsers: new Map([['voice-1', ['me']]]), voiceUserStates: new Map([['me', { ...FLAGS, game: JUNO }]]),
    });
    mount('me');
    expect(screen.queryByText('Playing Juno')).toBeNull();
    expect(join()).toBeNull();
  });

  it('goes away live when they stop playing, and when they leave the call', () => {
    mount();
    act(() => useVoiceStore.getState().setVoiceUserStatus('bob', FLAGS));
    expect(join()).toBeNull();
    act(() => useVoiceStore.getState().setVoiceUserStatus('bob', { ...FLAGS, game: JUNO }));
    expect(join()).toBeInTheDocument();
    act(() => useVoiceStore.getState().removeVoiceUser('voice-1', 'bob'));
    expect(join()).toBeNull();
  });

  it('does not pick a room from a snapshot that seats them twice', () => {
    useVoiceStore.setState({ voiceUsers: new Map([['voice-1', ['bob']], ['voice-2', ['bob']]]) });
    mount();
    expect(join()).toBeNull();
  });
});
