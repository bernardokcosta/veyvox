import { act, cleanup, renderHook } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { ConnectionState, DisconnectReason, Room, RoomEvent, Track } from 'livekit-client';
import { useLiveKit } from './useLiveKit';
import { useVoiceStore } from '../stores/voiceStore';

/**
 * A muted microphone is never on the air: not after the input device is lost
 * and re-acquired, not when the mute lands while a publish is in flight, and
 * not while LiveKit reconnects. Each test plays the part of the SDK's local
 * participant, so what it asserts is the state of the published tracks.
 */

interface FakeMicTrack { id: number; enabled: boolean; readyState: 'live' | 'ended' }
interface FakeMicPublication {
  source: Track.Source;
  isMuted: boolean;
  track: { mediaStreamTrack: FakeMicTrack; mute: () => Promise<void> };
}

const mocks = vi.hoisted(() => ({
  token: vi.fn(), connect: vi.fn(), disconnect: vi.fn(),
  generation: 1,
  nextTrackId: 0,
  inputEnded: [] as Array<() => Promise<void>>,
  audio: {
    acquireAudioSession: vi.fn(() => vi.fn()),
    hasVoiceSession: vi.fn(() => false),
    releaseInputStream: vi.fn(), resumeContext: vi.fn(),
    setVoiceProcessing: vi.fn(), setRnnoiseEnabled: vi.fn(),
    setInputDevice: vi.fn(), setInputVolume: vi.fn(), setVoiceGate: vi.fn(),
    onResumed: vi.fn(() => vi.fn()),
    onInputTrackEnded: vi.fn(),
    getStreamGeneration: vi.fn(), getFreshTrack: vi.fn(),
  },
}));
vi.mock('livekit-client', async importOriginal => {
  const sdk = await importOriginal<typeof import('livekit-client')>();
  return { ...sdk, Room: class extends sdk.Room { connect = mocks.connect; disconnect = mocks.disconnect; } };
});
vi.mock('../audio/AudioManager', () => ({ AudioManager: { getInstance: () => mocks.audio } }));
vi.mock('../audio/SpeakingDetector', () => ({
  SpeakingDetector: { getInstance: () => ({ clear: vi.fn(), syncTracks: vi.fn() }) },
}));
vi.mock('./useWebSocket', () => ({ wsSend: vi.fn(), getWsConnected: () => true }));
vi.mock('../utils/voice', () => ({ broadcastVoiceStatus: vi.fn(), clearSpaceVoiceForDmCall: vi.fn() }));
vi.mock('../utils/hwOverdrive', () => ({ deactivate: vi.fn() }));
vi.mock('../stores/spaceStore', () => ({
  useSpaceStore: Object.assign(() => false, { getState: () => ({ channelToSpaceMap: new Map(), members: [], dmChannels: [], spaces: [] }) }),
}));
vi.mock('../api/client', async original => ({ ...await original<typeof import('../api/client')>(), api: { livekit: { token: mocks.token, dmToken: mocks.token } } }));

/** The published microphones of the current room, in publish order. */
let published: FakeMicPublication[];
/** Set by a test to hold every `publishTrack` until it is resolved. */
let holdPublish: Promise<void> | null;
const getUserMedia = vi.fn();

/** Whether anyone in the room could hear this client. */
const onAir = () => published.some((pub) => !pub.isMuted && pub.track.mediaStreamTrack.enabled);

function wireParticipant(room: Room): void {
  const local = room.localParticipant;
  vi.spyOn(local, 'getTrackPublications').mockImplementation(() => [...published] as never);
  vi.spyOn(local, 'publishTrack').mockImplementation(async (raw) => {
    if (holdPublish) await holdPublish;
    const mediaStreamTrack = raw as unknown as FakeMicTrack;
    const publication: FakeMicPublication = {
      source: Track.Source.Microphone, isMuted: false,
      track: {
        mediaStreamTrack,
        mute: async () => { publication.isMuted = true; mediaStreamTrack.enabled = false; },
      },
    };
    published.push(publication);
    return publication as never;
  });
  vi.spyOn(local, 'unpublishTrack').mockImplementation(async (track) => {
    published = published.filter((pub) => pub.track !== (track as unknown));
    return undefined;
  });
  // The SDK mutes or unmutes the first microphone publication it finds.
  vi.spyOn(local, 'setMicrophoneEnabled').mockImplementation(async (enabled) => {
    const publication = published[0];
    if (!publication) return undefined;
    publication.isMuted = !enabled;
    publication.track.mediaStreamTrack.enabled = enabled;
    return publication as never;
  });
}

async function joined(): Promise<Room> {
  mocks.connect.mockImplementation(async function (this: Room) { wireParticipant(this); });
  const { result } = renderHook(() => useLiveKit());
  await act(async () => { await result.current.connect('channel'); });
  return result.current.room!;
}

beforeEach(() => {
  vi.clearAllMocks();
  vi.spyOn(console, 'log').mockImplementation(() => {});
  published = [];
  holdPublish = null;
  mocks.generation = 1;
  mocks.inputEnded = [];
  mocks.token.mockResolvedValue({ token: 'test', url: 'wss://example.invalid' });
  mocks.disconnect.mockImplementation(async function (this: Room) {
    this.emit(RoomEvent.Disconnected, DisconnectReason.CLIENT_INITIATED);
  });
  mocks.audio.resumeContext.mockResolvedValue(undefined);
  mocks.audio.setRnnoiseEnabled.mockResolvedValue(undefined);
  mocks.audio.setInputDevice.mockResolvedValue({});
  mocks.audio.getStreamGeneration.mockImplementation(() => mocks.generation);
  mocks.audio.getFreshTrack.mockImplementation((): FakeMicTrack => ({ id: ++mocks.nextTrackId, enabled: true, readyState: 'live' }));
  mocks.audio.onInputTrackEnded.mockImplementation((cb: () => Promise<void>) => {
    mocks.inputEnded = [cb];
    return () => { mocks.inputEnded = []; };
  });
  getUserMedia.mockReset().mockResolvedValue({ getTracks: () => [{ stop: vi.fn() }] });
  Object.defineProperty(navigator, 'mediaDevices', { configurable: true, value: { getUserMedia } });
  useVoiceStore.setState({ ...useVoiceStore.getInitialState(), isMuted: false });
});
afterEach(() => { cleanup(); vi.restoreAllMocks(); });

/** The device behind the microphone disappears; the pipeline then runs on another one. */
async function loseInput(): Promise<void> {
  mocks.audio.setInputDevice.mockImplementationOnce(async () => { mocks.generation++; return {}; });
  await act(async () => { await Promise.all(mocks.inputEnded.map((cb) => cb())); });
}

describe('losing the input device', () => {
  it('publishes the re-acquired microphone while unmuted', async () => {
    await joined();
    expect(onAir()).toBe(true);
    const before = published[0]!.track.mediaStreamTrack.id;

    await loseInput();

    expect(published).toHaveLength(1);
    expect(published[0]!.track.mediaStreamTrack.id).not.toBe(before);
    expect(onAir()).toBe(true);
  });

  it.each(['NotFoundError', 'OverconstrainedError'])('falls back to the default microphone when the chosen one is gone (%s)', async (name) => {
    useVoiceStore.setState({ inputDeviceId: 'usb-mic' });
    await joined();
    getUserMedia.mockRejectedValueOnce(Object.assign(new Error('gone'), { name }));
    mocks.audio.setInputDevice.mockClear();
    mocks.audio.setInputDevice.mockImplementation(async () => { mocks.generation++; return {}; });

    await act(async () => { await Promise.all(mocks.inputEnded.map((cb) => cb())); });

    expect(useVoiceStore.getState().inputDeviceId).toBe('default');
    expect(mocks.audio.setInputDevice).toHaveBeenLastCalledWith('default');
    expect(onAir()).toBe(true);
  });

  it('joins on the default microphone when the saved one no longer exists', async () => {
    useVoiceStore.setState({ inputDeviceId: 'usb-mic' });
    mocks.audio.setInputDevice.mockImplementation(async (id: string) => {
      if (id === 'usb-mic') throw Object.assign(new Error('gone'), { name: 'OverconstrainedError' });
      return {};
    });
    await joined();
    expect(useVoiceStore.getState().inputDeviceId).toBe('default');
    expect(onAir()).toBe(true);
  });

  it('stays silent while muted, and publishes the new device on unmute', async () => {
    await joined();
    const before = published[0]!.track.mediaStreamTrack.id;
    await act(async () => { useVoiceStore.setState({ isMuted: true }); });
    expect(onAir()).toBe(false);

    await loseInput();
    expect(onAir()).toBe(false);

    await act(async () => { useVoiceStore.setState({ isMuted: false }); });
    expect(onAir()).toBe(true);
    expect(published).toHaveLength(1);
    expect(published[0]!.track.mediaStreamTrack.id).not.toBe(before);
  });

  it('stays silent when the mute lands while the stale track is being withdrawn', async () => {
    const room = await joined();
    vi.mocked(room.localParticipant.unpublishTrack).mockImplementationOnce(async () => {
      published = [];
      useVoiceStore.setState({ isMuted: true });
      return undefined;
    });

    await loseInput();

    expect(onAir()).toBe(false);
  });
});

describe('muting while a publish is in flight', () => {
  async function joinWithPendingPublish(): Promise<() => Promise<void>> {
    let release!: () => void;
    holdPublish = new Promise<void>((resolve) => { release = resolve; });
    await joined();
    return () => act(async () => { release(); });
  }

  it.each([
    ['muted', { isMuted: true }],
    ['deafened', { isDeafened: true }],
    ['refused the microphone', { micPermissionDenied: true }],
  ])('leaves nothing on the air once %s', async (_label, patch) => {
    const release = await joinWithPendingPublish();
    const pending = mocks.audio.getFreshTrack.mock.results[0]!.value as FakeMicTrack;

    await act(async () => { useVoiceStore.setState(patch); });
    // The sender may already be running before the SDK reports the publication.
    expect(pending.enabled).toBe(false);

    await release();
    expect(onAir()).toBe(false);
  });

  it('publishes one microphone when muted and unmuted again before it completes', async () => {
    const release = await joinWithPendingPublish();
    await act(async () => { useVoiceStore.setState({ isMuted: true }); });
    await act(async () => { useVoiceStore.setState({ isMuted: false }); });

    await release();

    expect(published).toHaveLength(1);
    expect(onAir()).toBe(true);
    await act(async () => { useVoiceStore.setState({ isMuted: true }); });
    expect(onAir()).toBe(false);
  });
});

it('mutes at once while LiveKit reconnects, and stays muted afterwards', async () => {
  const room = await joined();
  expect(onAir()).toBe(true);
  act(() => { room.emit(RoomEvent.ConnectionStateChanged, ConnectionState.SignalReconnecting); });

  await act(async () => { useVoiceStore.setState({ isMuted: true }); });
  expect(onAir()).toBe(false);

  await act(async () => { room.emit(RoomEvent.ConnectionStateChanged, ConnectionState.Connected); });
  expect(onAir()).toBe(false);
  await act(async () => { useVoiceStore.setState({ isMuted: false }); });
  expect(onAir()).toBe(true);
});
