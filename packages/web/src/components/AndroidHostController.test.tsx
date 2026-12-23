import { act, cleanup, render } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { Channel, DmChannel, User } from '@veyvox/shared';

const livekit = vi.hoisted(() => ({ setCameraEnabled: vi.fn(() => Promise.resolve()) }));
vi.mock('../hooks/useWebSocket', () => ({ wsSend: vi.fn(() => true) }));
vi.mock('../hooks/useLiveKit', () => ({ getActiveRoom: () => ({ localParticipant: livekit }) }));
vi.mock('../audio/AudioManager', () => ({ AudioManager: { getInstance: () => ({
  hasVoiceSession: () => true, clearInputDenial: () => {}, resumeContext: () => Promise.resolve(), setInputDevice: () => Promise.resolve(null),
}) } }));

import { AndroidHostController } from './AndroidHostController';
import { installAndroidHost } from '../platform/androidHost';
import { showAndroidAlert } from '../platform/androidHost';
import { showChannelOnScreen } from '../utils/windowAttention';
import { wsSend } from '../hooks/useWebSocket';
import { useAuthStore } from '../stores/authStore';
import { useChatStore } from '../stores/chatStore';
import { useSpaceStore } from '../stores/spaceStore';
import { useUIStore } from '../stores/uiStore';
import { useVoiceStore } from '../stores/voiceStore';
import i18n, { initI18n } from '../i18n';

let port: MessagePort & { postMessage: ReturnType<typeof vi.fn> };
let stop: () => void;

function fromShell(message: Record<string, unknown>) {
  act(() => { port.onmessage?.call(port, new MessageEvent('message', { data: JSON.stringify(message) })); });
}
function connectShell(alerts: string[] = []) {
  port = { postMessage: vi.fn(), close: vi.fn(), onmessage: null } as unknown as typeof port;
  act(() => {
    window.dispatchEvent(new MessageEvent('message', { data: 'veyvox.android.host.v1', source: null, ports: [port] }));
  });
  fromShell({ type: 'ready', version: 1, apiLevel: 34, alerts });
}
/** Everything the page sent of one type, oldest first. */
function sent(type: string): Record<string, unknown>[] {
  return port.postMessage.mock.calls
    .map(([data]) => JSON.parse(String(data)) as Record<string, unknown>)
    .filter((message) => message.type === type);
}

beforeEach(async () => {
  await initI18n();
  vi.spyOn(navigator, 'userAgent', 'get').mockReturnValue('Mozilla/5.0 VeyvoxAndroid/1');
  stop = installAndroidHost();
  useAuthStore.setState({ user: { id: 'me' } as User });
  useSpaceStore.setState({
    channels: [{ id: 'voice', name: 'General' } as Channel],
    channelToSpaceMap: new Map([['voice', 'space']]),
    dmChannels: [{ id: 'dm', ownerId: null, members: [{ id: 'me', username: 'me' }, { id: 'ana', username: 'ana' }] } as unknown as DmChannel],
  });
  useVoiceStore.setState({
    currentVoiceChannelId: null, activeDmCall: null, outgoingCall: null, incomingCall: null,
    voiceConnectionStatus: 'disconnected', connectionError: null, isMuted: false, isDeafened: false,
    spaceMutedUserIds: new Set(), spaceDeafenedUserIds: new Set(), permissionMutedUserIds: new Set(),
    disconnectFn: null, isCameraOn: false,
  });
  useChatStore.setState({ unreadChannels: new Set(), readStates: new Map(), currentChannelId: null });
  useUIStore.setState({ toasts: [] });
});

afterEach(() => {
  cleanup();
  stop();
  vi.restoreAllMocks();
  vi.clearAllMocks();
});

describe('AndroidHostController calls', () => {
  it('does nothing until the shell offers its port, then reports the call already running', () => {
    useVoiceStore.setState({ currentVoiceChannelId: 'voice', voiceConnectionStatus: 'connected' });
    render(<AndroidHostController />);
    connectShell();
    expect(sent('labels').at(-1)).toMatchObject({ labels: { leave: i18n.t('voice:controls.disconnect') } });
    expect(sent('call')).toEqual([{
      type: 'call', active: true, title: 'General', text: i18n.t('voice:status.connected'), muted: false, canToggleMute: true,
    }]);
  });

  it('keeps the call through a reconnect and ends it when LiveKit gives up or the user leaves', () => {
    render(<AndroidHostController />);
    connectShell();
    expect(sent('call')).toEqual([{ type: 'call', active: false }]);
    act(() => useVoiceStore.setState({ currentVoiceChannelId: 'voice', voiceConnectionStatus: 'connected' }));
    // Another space opens: the channel is no longer listed, its name stays.
    act(() => useSpaceStore.setState({ channels: [] }));
    act(() => useVoiceStore.setState({ voiceConnectionStatus: 'reconnecting' }));
    expect(sent('call').at(-1)).toMatchObject({ active: true, title: 'General', text: i18n.t('voice:status.reconnecting') });
    act(() => useVoiceStore.setState({ voiceConnectionStatus: 'disconnected', connectionError: 'lost' }));
    expect(sent('call').at(-1)).toEqual({ type: 'call', active: false });
    act(() => useVoiceStore.setState({ connectionError: null, voiceConnectionStatus: 'connected' }));
    expect(sent('call').at(-1)).toMatchObject({ active: true });
    act(() => useVoiceStore.setState({ currentVoiceChannelId: null, voiceConnectionStatus: 'disconnected' }));
    expect(sent('call').at(-1)).toEqual({ type: 'call', active: false });
  });

  it('mutes through the call controls, and repeating a button changes nothing', () => {
    useVoiceStore.setState({ currentVoiceChannelId: 'voice', voiceConnectionStatus: 'connected' });
    render(<AndroidHostController />);
    connectShell();
    fromShell({ type: 'call-action', action: 'mute' });
    fromShell({ type: 'call-action', action: 'mute' });
    expect(useVoiceStore.getState().isMuted).toBe(true);
    expect(sent('call').at(-1)).toMatchObject({ muted: true, canToggleMute: true });
    fromShell({ type: 'call-action', action: 'unmute' });
    expect(useVoiceStore.getState().isMuted).toBe(false);
  });

  it('does not offer, or accept, an unmute a moderator holds back', () => {
    useVoiceStore.setState({ currentVoiceChannelId: 'voice', voiceConnectionStatus: 'connected', isMuted: true });
    render(<AndroidHostController />);
    connectShell();
    act(() => useVoiceStore.setState({ spaceMutedUserIds: new Set(['space:me']) }));
    expect(sent('call').at(-1)).toMatchObject({ muted: true, canToggleMute: false });
    fromShell({ type: 'call-action', action: 'unmute' });
    expect(useVoiceStore.getState().isMuted).toBe(true);
  });

  it('leaves a direct call, and cancels one nobody answered yet', () => {
    useVoiceStore.setState({ outgoingCall: { dmChannelId: 'dm', withCamera: false } });
    render(<AndroidHostController />);
    connectShell();
    expect(sent('call').at(-1)).toMatchObject({ active: true, title: 'ana' });
    fromShell({ type: 'call-action', action: 'leave' });
    expect(useVoiceStore.getState().outgoingCall).toBeNull();
    expect(wsSend).toHaveBeenLastCalledWith({ type: 'dm_call_end', dmChannelId: 'dm' });

    act(() => useVoiceStore.setState({ activeDmCall: { dmChannelId: 'dm' } }));
    fromShell({ type: 'call-action', action: 'leave' });
    expect(useVoiceStore.getState().activeDmCall).toBeNull();
    expect(sent('call').at(-1)).toEqual({ type: 'call', active: false });
  });

  it('turns the camera off in the background and only offers it on return', async () => {
    useVoiceStore.setState({ currentVoiceChannelId: 'voice', voiceConnectionStatus: 'connected', isLiveKitConnected: true, isCameraOn: true });
    render(<AndroidHostController />);
    connectShell();
    const visibility = vi.spyOn(document, 'visibilityState', 'get').mockReturnValue('hidden');
    await act(async () => { document.dispatchEvent(new Event('visibilitychange')); });
    expect(livekit.setCameraEnabled).toHaveBeenCalledExactlyOnceWith(false);
    expect(useVoiceStore.getState().isCameraOn).toBe(false);
    visibility.mockReturnValue('visible');
    await act(async () => { document.dispatchEvent(new Event('visibilitychange')); });
    expect(useVoiceStore.getState().isCameraOn).toBe(false);
    expect(useUIStore.getState().toasts.map((toast) => toast.message)).toEqual([i18n.t('mobile:android.cameraPaused')]);
  });
});

describe('AndroidHostController incoming calls', () => {
  const RING = { dmChannelId: 'dm', callerId: 'ana', callerName: 'ana' };

  it('answers only the call the button belongs to', () => {
    const connectFn = vi.fn(() => Promise.resolve());
    useVoiceStore.setState({ incomingCall: RING, connectFn, pendingDmCancels: new Set() });
    render(<AndroidHostController />);
    connectShell();
    fromShell({ type: 'call-action', action: 'accept', channelId: 'another-dm' });
    fromShell({ type: 'call-action', action: 'accept' });
    expect(connectFn).not.toHaveBeenCalled();
    expect(useVoiceStore.getState().incomingCall).toEqual(RING);
    fromShell({ type: 'call-action', action: 'decline', channelId: 'dm' });
    expect(wsSend).toHaveBeenLastCalledWith({ type: 'dm_call_reject', dmChannelId: 'dm' });
    expect(useVoiceStore.getState().incomingCall).toBeNull();

    act(() => useVoiceStore.setState({ incomingCall: RING }));
    fromShell({ type: 'call-action', action: 'accept', channelId: 'dm' });
    expect(connectFn).toHaveBeenCalledExactlyOnceWith('dm', true);
    expect(sent('call').at(-1)).toMatchObject({ active: true, title: 'ana' });
  });

  it('withdraws the notification when the ring ends any other way', () => {
    useVoiceStore.setState({ incomingCall: RING });
    render(<AndroidHostController />);
    connectShell();
    expect(sent('clear-call')).toHaveLength(0);
    act(() => useVoiceStore.setState({ incomingCall: null }));
    expect(sent('clear-call')).toHaveLength(1);
  });
});

describe('AndroidHostController message notifications', () => {
  const cleared = () => sent('clear').map((message) => message.channelId);

  it('withdraws one read here or on another device, and keeps the rest', () => {
    useChatStore.setState({ unreadChannels: new Set(['dm', 'other']), readStates: new Map([['dm', '1']]) });
    render(<AndroidHostController />);
    connectShell();
    act(() => {
      for (const channelId of ['dm', 'other', 'voice']) showAndroidAlert({ kind: 'channel', title: 't', body: 'b', channelId });
    });
    // The chat of a voice channel never turns unread, so it was not read either.
    act(() => useChatStore.setState({ unreadChannels: new Set(['other']) }));
    expect(cleared()).toEqual(['dm']);
  });

  it('keeps one of the open conversation until the app is on screen again', () => {
    const leave = showChannelOnScreen('dm');
    useChatStore.setState({ currentChannelId: 'dm', readStates: new Map([['dm', '1']]) });
    render(<AndroidHostController />);
    connectShell();
    const visibility = vi.spyOn(document, 'visibilityState', 'get').mockReturnValue('hidden');
    act(() => { showAndroidAlert({ kind: 'dm', title: 't', body: 'b', channelId: 'dm' }); });
    // The hidden message list acknowledges what arrives.
    act(() => useChatStore.setState({ unreadChannels: new Set() }));
    expect(cleared()).toEqual([]);
    visibility.mockReturnValue('visible');
    act(() => { document.dispatchEvent(new Event('visibilitychange')); });
    expect(cleared()).toEqual(['dm']);
    leave();
  });

  it('settles those of an earlier page once the unread state is known', () => {
    render(<AndroidHostController />);
    connectShell(['dm', 'other']);
    expect(cleared()).toEqual([]);
    act(() => useChatStore.setState({ unreadChannels: new Set(['other']) }));
    expect(cleared()).toEqual(['dm']);
  });

  it('withdraws everything when the account signs out', () => {
    render(<AndroidHostController />);
    connectShell();
    act(() => useAuthStore.setState({ user: { id: 'me', displayName: 'Me' } as User }));
    expect(sent('clear-all')).toHaveLength(0);
    act(() => useAuthStore.setState({ user: null }));
    expect(sent('clear-all')).toHaveLength(1);
  });

  it('explains a capture request Android never showed, once', () => {
    render(<AndroidHostController />);
    connectShell();
    fromShell({ type: 'media-denied', reason: 'server_declined' });
    expect(useUIStore.getState().toasts).toHaveLength(0);
    fromShell({ type: 'media-denied', reason: 'system_blocked' });
    fromShell({ type: 'media-denied', reason: 'system_blocked' });
    expect(useUIStore.getState().toasts).toHaveLength(1);
    act(() => useUIStore.getState().toasts[0]!.action!.onClick());
    expect(sent('open-settings')).toHaveLength(1);
  });
});
