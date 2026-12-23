import { act, cleanup, renderHook } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { ConnectionError, ConnectionErrorReason, Room, RoomEvent, DisconnectReason, ConnectionState, Track, TrackEvent } from 'livekit-client';
import type { DiagnosticEvent } from '@veyvox/shared/src/diagnostics';
import { useLiveKit } from './useLiveKit';
import { useVoiceStore } from '../stores/voiceStore';
import { useSettingsStore } from '../stores/settingsStore';
import { HttpError } from '../api/client';
import { REJOIN_DELAYS_MS } from '../utils/voiceAutoRejoin';

const mocks = vi.hoisted(() => ({
  token: vi.fn(),
  connect: vi.fn(), disconnect: vi.fn(),
  audio: {
    acquireAudioSession: vi.fn(() => vi.fn()),
    hasVoiceSession: vi.fn(() => false),
    releaseInputStream: vi.fn(), resumeContext: vi.fn(),
    setVoiceProcessing: vi.fn(), setRnnoiseEnabled: vi.fn(),
    setInputDevice: vi.fn(), setInputVolume: vi.fn(), setVoiceGate: vi.fn(),
    onResumed: vi.fn(() => vi.fn()), onInputTrackEnded: vi.fn(() => vi.fn()),
    getStreamGeneration: () => 1, getFreshTrack: () => null,
  },
  scheduleScreenShareOverdrive: vi.fn(),
  syncScreenShareAudio: vi.fn(),
  applyOverdrive: vi.fn(),
  recordDiagnostic: vi.fn(),
}));
vi.mock('livekit-client', async importOriginal => {
  const sdk = await importOriginal<typeof import('livekit-client')>();
  return { ...sdk, Room: class extends sdk.Room {
    connect = mocks.connect;
    disconnect = mocks.disconnect;
  } };
});
vi.mock('../audio/AudioManager', () => ({ AudioManager: { getInstance: () => mocks.audio } }));
vi.mock('../audio/SpeakingDetector', () => ({
  SpeakingDetector: { getInstance: () => ({ clear: vi.fn(), syncTracks: vi.fn() }) },
}));
vi.mock('./useWebSocket', () => ({ wsSend: vi.fn(), getWsConnected: () => true }));
vi.mock('../utils/voice', () => ({ broadcastVoiceStatus: vi.fn(), clearSpaceVoiceForDmCall: vi.fn() }));
vi.mock('../utils/hwOverdrive', () => ({ deactivate: vi.fn() }));
vi.mock('../utils/diagnostics', () => ({ recordDiagnostic: mocks.recordDiagnostic }));
vi.mock('../utils/screenShare', async importOriginal => {
  const original = await importOriginal<typeof import('../utils/screenShare')>();
  return {
    ...original,
    scheduleScreenShareOverdrive: mocks.scheduleScreenShareOverdrive,
    syncScreenShareAudio: mocks.syncScreenShareAudio,
    applyOverdrive: mocks.applyOverdrive,
  };
});
vi.mock('../stores/spaceStore', () => ({
  useSpaceStore: Object.assign(() => false, { getState: () => ({ channelToSpaceMap: new Map(), members: [], dmChannels: [], spaces: [] }) }),
}));
vi.mock('../api/client', async original => ({ ...await original<typeof import('../api/client')>(), api: { livekit: { token: mocks.token, dmToken: mocks.token } } }));

beforeEach(() => {
  vi.clearAllMocks();
  mocks.token.mockResolvedValue({ token: 'test', url: 'wss://example.invalid' });
  mocks.audio.resumeContext.mockResolvedValue(undefined);
  mocks.audio.setRnnoiseEnabled.mockResolvedValue(undefined);
  mocks.audio.setInputDevice.mockResolvedValue(null);
  useVoiceStore.setState({ ...useVoiceStore.getInitialState(), isMuted: false });
  mocks.connect.mockResolvedValue(undefined);
  mocks.syncScreenShareAudio.mockResolvedValue(undefined);
  mocks.applyOverdrive.mockResolvedValue(true);
  mocks.disconnect.mockImplementation(async function (this: Room) {
    this.emit(RoomEvent.Disconnected, DisconnectReason.CLIENT_INITIATED);
  });
});
afterEach(() => { cleanup(); vi.restoreAllMocks(); });

describe('returning to a call that dropped', () => {
  const online = () => mocks.connect.mock.calls.length;
  /** Joined, then dropped by the network, as LiveKit reports it after its own attempts. */
  async function dropped(reason = DisconnectReason.STATE_MISMATCH) {
    useVoiceStore.setState({ currentVoiceChannelId: 'channel' });
    const { result, unmount } = renderHook(() => useLiveKit());
    await act(async () => { await result.current.connect('channel'); });
    vi.useFakeTimers();
    act(() => { result.current.room!.emit(RoomEvent.Disconnected, reason); });
    return { hook: result, unmount };
  }
  afterEach(() => { cleanup(); vi.useRealTimers(); });

  it('keeps the channel when a retry fails, and leaves it when a first join does', async () => {
    const { hook } = await dropped();
    mocks.connect.mockRejectedValueOnce(new Error('offline'));
    await act(async () => { await hook.current.connect('channel', false, { keepIntent: true }); });
    expect(useVoiceStore.getState()).toMatchObject({
      currentVoiceChannelId: 'channel', connectionError: 'network_disconnect', voiceConnectionStatus: 'disconnected', isLiveKitConnected: false,
    });
    expect(hook.current.isConnecting).toBe(false);

    mocks.connect.mockRejectedValueOnce(new Error('offline'));
    await act(async () => { await hook.current.connect('channel'); });
    expect(useVoiceStore.getState()).toMatchObject({ currentVoiceChannelId: null, connectionError: 'connect_failed' });
  });

  it('leaves the channel when the server refuses the retry', async () => {
    const { hook } = await dropped();
    mocks.token.mockRejectedValueOnce(new HttpError(403, 'no'));
    await act(async () => { await hook.current.connect('channel', false, { keepIntent: true }); });
    expect(useVoiceStore.getState()).toMatchObject({ currentVoiceChannelId: null, connectionError: 'connect_failed' });
  });

  it('comes back by itself, with the mute kept and nothing else published', async () => {
    useVoiceStore.setState({ isMuted: true });
    const { hook } = await dropped();
    useVoiceStore.setState({ isMuted: true, isCameraOn: true });
    expect(online()).toBe(1);
    await act(async () => { await vi.advanceTimersByTimeAsync(REJOIN_DELAYS_MS[0]); });
    expect(online()).toBe(2);
    expect(hook.current.isConnected).toBe(true);
    expect(useVoiceStore.getState()).toMatchObject({
      voiceConnectionStatus: 'connected', connectionError: null, voiceRejoinPending: false, isMuted: true, isCameraOn: false,
    });
  });

  it.each([
    ['another device joined', DisconnectReason.DUPLICATE_IDENTITY],
    ['a moderator removed the user', DisconnectReason.PARTICIPANT_REMOVED],
    ['the room was deleted', DisconnectReason.ROOM_DELETED],
    ['the user left', DisconnectReason.CLIENT_INITIATED],
  ])('never comes back after %s', async (_name, reason) => {
    await dropped(reason);
    await act(async () => { await vi.advanceTimersByTimeAsync(300_000); });
    expect(online()).toBe(1);
  });

  it('stops when the user disconnects, joins another channel, or the app unmounts the call', async () => {
    const first = await dropped();
    await act(async () => { await first.hook.current.disconnect(); await vi.advanceTimersByTimeAsync(300_000); });
    expect(online()).toBe(1);
    first.unmount(); vi.useRealTimers();

    const second = await dropped();
    await act(async () => {
      useVoiceStore.setState({ currentVoiceChannelId: 'other' });
      await second.hook.current.connect('other');
      await vi.advanceTimersByTimeAsync(300_000);
    });
    expect(online()).toBe(3);
    second.unmount(); vi.useRealTimers();

    const third = await dropped();
    third.unmount();
    await act(async () => { await vi.advanceTimersByTimeAsync(300_000); });
    expect(online()).toBe(4);
  });
});

describe('voice capture teardown', () => {
  it('preserves capture when a waiting DM is canceled before a space retry finishes resuming audio', async () => {
    const outgoing = { dmChannelId: 'dm', withCamera: false };
    useVoiceStore.setState({ currentVoiceChannelId: 'space', outgoingCall: outgoing });
    let ownsAudio = false;
    mocks.audio.acquireAudioSession.mockImplementationOnce(() => {
      ownsAudio = true;
      return () => { ownsAudio = false; };
    });
    mocks.audio.hasVoiceSession.mockImplementationOnce(() => ownsAudio);
    let finish!: () => void;
    mocks.audio.resumeContext.mockReturnValueOnce(new Promise<void>(resolve => { finish = resolve; }));
    const { result } = renderHook(() => useLiveKit());
    let connecting!: Promise<void>;
    act(() => { connecting = result.current.connect('space'); });
    expect(useVoiceStore.getState().voiceConnectionStatus).toBe('disconnected');

    act(() => { useVoiceStore.getState().abandonOutgoingCall(outgoing); });
    expect(useVoiceStore.getState().outgoingCall).toBeNull();
    expect(mocks.audio.releaseInputStream).not.toHaveBeenCalled();
    await act(async () => { finish(); await connecting; });
    expect(useVoiceStore.getState().isLiveKitConnected).toBe(true);
    await act(async () => { await result.current.disconnect(); });
    expect(mocks.audio.releaseInputStream).toHaveBeenCalledOnce();
    expect(ownsAudio).toBe(false);
  });

  it('does not retire the newer room audio hold when a superseded resume resolves', async () => {
    const releaseOld = vi.fn(), releaseNew = vi.fn();
    mocks.audio.acquireAudioSession.mockReturnValueOnce(releaseOld).mockReturnValueOnce(releaseNew);
    let finish!: () => void;
    mocks.audio.resumeContext.mockReturnValueOnce(new Promise<void>(resolve => { finish = resolve; }));
    const { result } = renderHook(() => useLiveKit());
    let old!: Promise<void>;
    act(() => { old = result.current.connect('old'); });
    await act(async () => { await result.current.connect('new'); });
    expect(mocks.audio.acquireAudioSession).toHaveBeenCalledTimes(2);
    expect(releaseOld).toHaveBeenCalledOnce();
    await act(async () => { finish(); await old; });
    expect(releaseOld).toHaveBeenCalledOnce();
    expect(releaseNew).not.toHaveBeenCalled();
    await act(async () => { await result.current.disconnect(); });
    expect(releaseNew).toHaveBeenCalledOnce();
  });

  it('keeps the hook connecting during a signal-only reconnect', async () => {
    const { result } = renderHook(() => useLiveKit());
    await act(async () => { await result.current.connect('channel'); });
    act(() => { result.current.room!.emit(RoomEvent.ConnectionStateChanged, ConnectionState.SignalReconnecting); });
    expect(result.current.isConnecting).toBe(true);
    expect(useVoiceStore.getState().voiceConnectionStatus).toBe('reconnecting');
  });

  it('never advertises a disconnected room as connecting', async () => {
    const { result } = renderHook(() => useLiveKit());
    await act(async () => { await result.current.connect('channel'); });
    const statuses: string[] = [];
    const unsubscribe = useVoiceStore.subscribe(s => statuses.push(s.voiceConnectionStatus));
    act(() => {
      result.current.room!.emit(RoomEvent.ConnectionStateChanged, ConnectionState.Disconnected);
      result.current.room!.emit(RoomEvent.Disconnected, DisconnectReason.STATE_MISMATCH);
    });
    unsubscribe();
    expect(statuses).not.toContain('connecting');
    expect(useVoiceStore.getState().voiceConnectionStatus).toBe('disconnected');
  });
  it('preserves voice intent across Reconnecting → Connected', async () => {
    useVoiceStore.setState({ currentVoiceChannelId: 'channel' });
    const leaveSpy = vi.spyOn(useVoiceStore.getState(), 'leaveVoice');
    const { result } = renderHook(() => useLiveKit());
    await act(async () => { await result.current.connect('channel'); });

    act(() => { result.current.room!.emit(RoomEvent.ConnectionStateChanged, ConnectionState.Reconnecting); });
    expect(useVoiceStore.getState().voiceConnectionStatus).toBe('reconnecting');
    expect(useVoiceStore.getState().currentVoiceChannelId).toBe('channel');

    act(() => { result.current.room!.emit(RoomEvent.ConnectionStateChanged, ConnectionState.Connected); });
    expect(useVoiceStore.getState().voiceConnectionStatus).toBe('connected');
    expect(leaveSpy).not.toHaveBeenCalled();
    expect(useVoiceStore.getState().currentVoiceChannelId).toBe('channel');
  });

  it('uses the bounded screen-share sender scheduler after reconnect and track restart', async () => {
    const { result } = renderHook(() => useLiveKit());
    await act(async () => { await result.current.connect('channel'); });
    useVoiceStore.setState({ isScreenSharing: true });

    act(() => {
      result.current.room!.emit(RoomEvent.ConnectionStateChanged, ConnectionState.Reconnecting);
      result.current.room!.emit(RoomEvent.ConnectionStateChanged, ConnectionState.Connected);
    });
    expect(mocks.scheduleScreenShareOverdrive).toHaveBeenCalledOnce();

    let restart!: () => void;
    const track = {
      on: vi.fn((event: TrackEvent, handler: () => void) => {
        if (event === TrackEvent.Restarted) restart = handler;
      }),
    };
    act(() => {
      result.current.room!.emit(RoomEvent.LocalTrackPublished, {
        source: Track.Source.ScreenShare,
        track,
      } as never);
      restart();
    });

    expect(track.on).toHaveBeenCalledWith(TrackEvent.Restarted, expect.any(Function));
    expect(mocks.scheduleScreenShareOverdrive).toHaveBeenCalledTimes(2);
  });

  it('clears voice intent for a terminal semantic disconnect', async () => {
    useVoiceStore.setState({ currentVoiceChannelId: 'channel' });
    const { result } = renderHook(() => useLiveKit());
    await act(async () => { await result.current.connect('channel'); });

    act(() => { result.current.room!.emit(RoomEvent.Disconnected, DisconnectReason.PARTICIPANT_REMOVED); });

    expect(useVoiceStore.getState().voiceConnectionStatus).toBe('disconnected');
    expect(useVoiceStore.getState().currentVoiceChannelId).toBeNull();
  });

  it('reports initial connect failure after the SDK emits Disconnected', async () => {
    mocks.connect.mockImplementationOnce(async function (this: Room) {
      this.emit(RoomEvent.Disconnected, DisconnectReason.JOIN_FAILURE);
      throw new Error('connection rejected');
    });
    useVoiceStore.setState({ currentVoiceChannelId: 'channel' });
    const { result } = renderHook(() => useLiveKit());
    await act(async () => { await result.current.connect('channel'); });
    expect(result.current.connectionError).toBe('connect_failed');
    expect(useVoiceStore.getState().connectionError).toBe('connect_failed');
    expect(useVoiceStore.getState().currentVoiceChannelId).toBeNull();
    expect(result.current.isConnecting).toBe(false);
    expect(result.current.isConnected).toBe(false);
  });
  it('clears connecting state and ignores a late token after leave', async () => {
    let finish!: (token: { token: string; url: string }) => void;
    mocks.token.mockReturnValueOnce(new Promise(r => { finish = r; }));
    const { result } = renderHook(() => useLiveKit());
    let connecting!: Promise<void>;
    await act(async () => { connecting = result.current.connect('channel'); });
    expect(result.current.isConnecting).toBe(true);
    await act(async () => { await result.current.disconnect(); });
    expect(result.current.isConnecting).toBe(false);
    await act(async () => { finish({ token: 'late', url: 'wss://example.invalid' }); await connecting; });
    expect(mocks.connect).not.toHaveBeenCalled();
    expect(mocks.audio.releaseInputStream).toHaveBeenCalledTimes(1);
  });

  it('releases once on connected unmount despite the SDK disconnected event', async () => {
    const { result, unmount } = renderHook(() => useLiveKit());
    await act(async () => { await result.current.connect('channel'); });
    unmount();
    expect(mocks.audio.releaseInputStream).toHaveBeenCalledTimes(1);
    expect(mocks.disconnect).toHaveBeenCalledTimes(1);
  });

  it('does not publish a late acquisition into the room that was left', async () => {
    let finish!: () => void;
    mocks.audio.setInputDevice.mockReturnValueOnce(new Promise<void>(r => { finish = r; }));
    const { result } = renderHook(() => useLiveKit());
    await act(async () => { await result.current.connect('channel'); });
    await act(async () => { await result.current.disconnect(); });
    await act(async () => { finish(); });
    expect(mocks.audio.setInputVolume).not.toHaveBeenCalled();
  });

  it('releases pre-armed capture even when no Room exists', async () => {
    const { result } = renderHook(() => useLiveKit());
    await act(async () => { await result.current.disconnect(); });
    expect(mocks.audio.releaseInputStream).toHaveBeenCalledTimes(1);
  });

  it('releases before awaiting SDK teardown', async () => {
    const { result } = renderHook(() => useLiveKit());
    await act(async () => { await result.current.connect('channel'); });
    let finish!: () => void;
    mocks.disconnect.mockReturnValueOnce(new Promise<void>(r => { finish = r; }));
    let leaving!: Promise<void>;
    act(() => { leaving = result.current.disconnect(); });
    expect(mocks.audio.releaseInputStream).toHaveBeenCalledTimes(1);
    await act(async () => { finish(); await leaving; });
  });

  it.each([DisconnectReason.PARTICIPANT_REMOVED, undefined])('releases on a terminal room event (%s)', async reason => {
    const { result } = renderHook(() => useLiveKit());
    await act(async () => { await result.current.connect('channel'); });
    act(() => { result.current.room!.emit(RoomEvent.Disconnected, reason); });
    expect(mocks.audio.releaseInputStream).toHaveBeenCalledTimes(1);
  });

  it('retains voice intent and exposes retry after an exhausted network reconnect', async () => {
    useVoiceStore.setState({ currentVoiceChannelId: 'channel' });
    const { result } = renderHook(() => useLiveKit());
    await act(async () => { await result.current.connect('channel'); });

    act(() => { result.current.room!.emit(RoomEvent.Disconnected, undefined); });

    expect(useVoiceStore.getState().currentVoiceChannelId).toBe('channel');
    expect(result.current.connectionError).toBe('network_disconnect');
    expect(useVoiceStore.getState().connectionError).toBe('network_disconnect');
    expect(useVoiceStore.getState().voiceConnectionStatus).toBe('disconnected');
  });

  it('keeps capture warm while switching channels and ignores stale room events', async () => {
    const { result } = renderHook(() => useLiveKit());
    await act(async () => { await result.current.connect('first'); });
    const oldRoom = result.current.room!;
    await act(async () => { await result.current.connect('second'); });
    act(() => { oldRoom.emit(RoomEvent.Disconnected, DisconnectReason.PARTICIPANT_REMOVED); });
    expect(mocks.audio.releaseInputStream).not.toHaveBeenCalled();
    expect(result.current.connectedChannelId).toBe('second');
  });

  it('starts tearing down the old room before resumeContext resolves on channel switch', async () => {
    const { result } = renderHook(() => useLiveKit());
    await act(async () => { await result.current.connect('first'); });
    expect(mocks.disconnect).not.toHaveBeenCalled();
    let releaseResume!: () => void;
    mocks.audio.resumeContext.mockReturnValueOnce(new Promise<void>(r => { releaseResume = r; }));
    let switching!: Promise<void>;
    act(() => { switching = result.current.connect('second'); });
    // The old room's teardown has started even though resume is still pending.
    expect(mocks.disconnect).toHaveBeenCalledTimes(1);
    await act(async () => { releaseResume(); await switching; });
    expect(result.current.connectedChannelId).toBe('second');
  });

  it('releases pre-armed capture when the token request fails', async () => {
    mocks.token.mockRejectedValueOnce(new Error('token unavailable'));
    const { result } = renderHook(() => useLiveKit());
    await act(async () => { await result.current.connect('channel'); });
    expect(mocks.audio.releaseInputStream).toHaveBeenCalledTimes(1);
  });

  it('releases on unmount before a Room exists and cancels pending connect', async () => {
    let finish!: () => void;
    mocks.audio.resumeContext.mockReturnValueOnce(new Promise<void>(r => { finish = r; }));
    const { result, unmount } = renderHook(() => useLiveKit());
    let connecting!: Promise<void>;
    act(() => { connecting = result.current.connect('channel'); });
    unmount();
    expect(mocks.audio.releaseInputStream).toHaveBeenCalledTimes(1);
    await act(async () => { finish(); await connecting; });
    expect(mocks.token).not.toHaveBeenCalled();
  });

  it('does not reacquire after leaving during noise-suppressor initialization', async () => {
    let finish!: () => void;
    mocks.audio.setRnnoiseEnabled.mockReturnValueOnce(new Promise<void>(r => { finish = r; }));
    const { result } = renderHook(() => useLiveKit());
    await act(async () => { await result.current.connect('channel'); });
    await act(async () => { await result.current.disconnect(); });
    await act(async () => { finish(); });
    expect(mocks.audio.setInputDevice).not.toHaveBeenCalled();
  });

  it('does not let an old disconnect clear a new call after SDK teardown', async () => {
    const { result } = renderHook(() => useLiveKit());
    await act(async () => { await result.current.connect('first'); });
    let finish!: () => void;
    mocks.disconnect.mockReturnValueOnce(new Promise<void>(r => { finish = r; }));
    let leaving!: Promise<void>;
    act(() => { leaving = result.current.disconnect(); });
    await act(async () => { await result.current.connect('second'); });
    await act(async () => { finish(); await leaving; });
    expect(mocks.audio.releaseInputStream).toHaveBeenCalledTimes(1);
    expect(result.current.isConnected).toBe(true);
    expect(result.current.connectedChannelId).toBe('second');
  });
});

describe('voice failure diagnostics', () => {
  const failures = () => mocks.recordDiagnostic.mock.calls.map(([event]) => event as DiagnosticEvent)
    .filter((event) => event.event !== 'voice-state');

  it('reports a failed connect once, by error class and reason, without the room', async () => {
    mocks.connect.mockImplementationOnce(async function (this: Room) {
      this.emit(RoomEvent.Disconnected, DisconnectReason.JOIN_FAILURE);
      throw ConnectionError.serverUnreachable('could not reach wss://private.example', 503);
    });
    const { result } = renderHook(() => useLiveKit());
    await act(async () => { await result.current.connect('private-channel'); });
    expect(failures()).toEqual([expect.objectContaining({
      event: 'voice-connect-failed', subsystem: 'voice', level: 'error', errorName: 'ConnectionError',
      status: 503, reason: ConnectionErrorReason.ServerUnreachable,
    })]);
    expect(JSON.stringify(failures())).not.toContain('private');
  });

  it('does not report an attempt the user already left', async () => {
    let fail!: (error: Error) => void;
    mocks.token.mockReturnValueOnce(new Promise((_, reject) => { fail = reject; }));
    const { result } = renderHook(() => useLiveKit());
    let connecting!: Promise<void>;
    await act(async () => { connecting = result.current.connect('channel'); });
    await act(async () => { await result.current.disconnect(); });
    await act(async () => { fail(new Error('late')); await connecting; });
    expect(failures()).toEqual([]);
  });

  it('reports a live track update that failed', async () => {
    vi.spyOn(console, 'warn').mockImplementation(() => {});
    const { result } = renderHook(() => useLiveKit());
    await act(async () => { await result.current.connect('channel'); });
    mocks.syncScreenShareAudio.mockRejectedValueOnce(new DOMException('private', 'NotReadableError'));
    await act(async () => { useVoiceStore.setState({ isScreenSharing: true }); });
    expect(failures()).toEqual([expect.objectContaining({ event: 'voice-track-failed', errorName: 'NotReadableError' })]);
  });

  it('reports an unreadable data message once per room', async () => {
    const { result } = renderHook(() => useLiveKit());
    await act(async () => { await result.current.connect('channel'); });
    const send = (text: string) => act(() => {
      result.current.room!.emit(RoomEvent.DataReceived, new TextEncoder().encode(text), { identity: 'u2:Bob' } as never);
    });
    send(JSON.stringify({ type: 'deafen', deafened: true }));
    send('private text');
    send('more private text');
    expect(failures()).toEqual([expect.objectContaining({ event: 'voice-data-invalid', level: 'warning', errorName: 'SyntaxError' })]);
    expect(JSON.stringify(failures())).not.toContain('private');
  });
});

describe('screen-share audio published mid-stream', () => {
  // A streamer can turn System Audio on after starting (#301). Stream tracks
  // are only subscribed while watching, and the watch click subscribed the
  // publications that existed then, so an audio track published later stayed
  // unsubscribed and a viewer already watching never heard it.
  function publishFromRemote(room: Room, source: Track.Source, watching: boolean) {
    useVoiceStore.setState({ watchingStreams: new Set(watching ? ['u2'] : []) });
    const publication = { source, setSubscribed: vi.fn() };
    const participant = { identity: 'u2:Bob' };
    act(() => { room.emit(RoomEvent.TrackPublished, publication as never, participant as never); });
    return publication;
  }

  it('subscribes the audio for a viewer already watching that stream', async () => {
    const { result } = renderHook(() => useLiveKit());
    await act(async () => { await result.current.connect('channel'); });
    const publication = publishFromRemote(result.current.room!, Track.Source.ScreenShareAudio, true);
    expect(publication.setSubscribed).toHaveBeenCalledWith(true);
  });

  it('applies a System Audio change to the live share', async () => {
    mocks.syncScreenShareAudio.mockResolvedValue(undefined);
    const { result } = renderHook(() => useLiveKit());
    await act(async () => { await result.current.connect('channel'); });
    await act(async () => { useVoiceStore.setState({ isScreenSharing: true }); });
    mocks.syncScreenShareAudio.mockClear();

    await act(async () => { useVoiceStore.getState().setScreenShareConfig({ shareAudio: false }); });

    expect(mocks.syncScreenShareAudio).toHaveBeenCalledWith(result.current.room);
  });

  it('turns the switch off when the local screen-share audio is unpublished from outside', async () => {
    const { result } = renderHook(() => useLiveKit());
    await act(async () => { await result.current.connect('channel'); });
    useVoiceStore.setState({ isScreenSharing: true, screenShareAudio: 'published' });
    act(() => {
      const room = result.current.room!;
      room.emit(RoomEvent.LocalTrackUnpublished, { source: Track.Source.ScreenShareAudio } as never, room.localParticipant);
    });
    expect(useVoiceStore.getState().screenShareAudio).toBe('unavailable');
  });

  it('leaves it alone for someone not watching', async () => {
    const { result } = renderHook(() => useLiveKit());
    await act(async () => { await result.current.connect('channel'); });
    const publication = publishFromRemote(result.current.room!, Track.Source.ScreenShareAudio, false);
    expect(publication.setSubscribed).not.toHaveBeenCalled();
  });
});

describe('current instance media policy and private tokens', () => {
  const limits = (maxBitrateKbps: number) => ({
    maxBitrateKbps, minBitrateKbps: 500, bitrateStepKbps: 500,
    allowedResolutions: [540, 720, 1080], allowedFramerates: [30, 45, 60],
    maxResolution: 1080, maxFramerate: 60,
    bitrateMatrixOverrides: null, allowCustomBitrate: true,
  });

  it('fetches a private native channel token and connects to its configured media URL', async () => {
    const { result } = renderHook(() => useLiveKit());
    await act(async () => { await result.current.connect('channel'); });
    expect(mocks.token).toHaveBeenCalledWith('channel');
    expect(mocks.connect).toHaveBeenCalledWith('wss://example.invalid', 'test', expect.any(Object));
    expect(useVoiceStore.getState()).not.toHaveProperty('livekitHostOrigin');
  });

  it('fetches a private native DM token without a call-origin registry', async () => {
    const { result } = renderHook(() => useLiveKit());
    await act(async () => { await result.current.connect('dm-1', true); });
    expect(mocks.token).toHaveBeenCalledWith('dm-1');
    expect(useVoiceStore.getState()).not.toHaveProperty('livekitHostOrigin');
  });

  it('keeps the SDK default microphone bitrate in a DM call, which has no channel quality', async () => {
    const { result } = renderHook(() => useLiveKit());
    await act(async () => { await result.current.connect('dm-1', true); });
    expect(result.current.room!.options.publishDefaults?.audioPreset?.maxBitrate).toBeGreaterThan(0);
  });

  it('re-applies the encoding when the host limits arrive after the share started', async () => {
    useSettingsStore.setState({ streamingLimits: null });
    useVoiceStore.setState({
      screenShareConfig: { height: 1080, fps: 60, mode: 'gaming', customBitrateKbps: null, shareAudio: false, codec: 'vp9' },
    });
    const { result } = renderHook(() => useLiveKit());
    await act(async () => { await result.current.connect('channel'); });
    const room = result.current.room!;
    const mediaStreamTrack = { applyConstraints: vi.fn().mockResolvedValue(undefined), contentHint: '', getSettings: () => ({}) };
    vi.spyOn(room.localParticipant, 'getTrackPublications').mockReturnValue([
      { source: Track.Source.ScreenShare, videoTrack: { mediaStreamTrack } },
    ] as never);
    await act(async () => { useVoiceStore.setState({ isScreenSharing: true }); });
    expect(mocks.applyOverdrive).toHaveBeenLastCalledWith(room, Track.Source.ScreenShare, expect.objectContaining({ maxBitrate: 8_000_000 }));

    await act(async () => { useSettingsStore.setState({ streamingLimits: limits(3000) }); });

    expect(mocks.applyOverdrive).toHaveBeenLastCalledWith(room, Track.Source.ScreenShare, expect.objectContaining({ maxBitrate: 3_000_000 }));
  });
});
