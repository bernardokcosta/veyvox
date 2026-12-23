import { act, cleanup, renderHook } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { Room, RoomEvent, Track, VideoQuality } from 'livekit-client';

const mocks = vi.hoisted(() => ({
  audio: {
    acquireAudioSession: vi.fn(() => vi.fn()), hasVoiceSession: () => false,
    releaseInputStream: vi.fn(), resumeContext: async () => {},
    setVoiceProcessing: vi.fn(), setRnnoiseEnabled: async () => {},
    setInputDevice: async () => null, setInputVolume: vi.fn(), setVoiceGate: vi.fn(),
    onResumed: () => vi.fn(), onInputTrackEnded: () => vi.fn(),
    getStreamGeneration: () => 1, getFreshTrack: () => null,
  },
}));
vi.mock('livekit-client', async importOriginal => {
  const sdk = await importOriginal<typeof import('livekit-client')>();
  return { ...sdk, Room: class extends sdk.Room { connect = async () => {}; disconnect = async () => {}; } };
});
vi.mock('../audio/AudioManager', () => ({ AudioManager: { getInstance: () => mocks.audio } }));
vi.mock('../audio/SpeakingDetector', () => ({ SpeakingDetector: { getInstance: () => ({ clear: vi.fn(), syncTracks: vi.fn() }) } }));
vi.mock('./useWebSocket', () => ({ wsSend: vi.fn(), getWsConnected: () => true }));
vi.mock('../utils/voice', () => ({ broadcastVoiceStatus: vi.fn(), clearSpaceVoiceForDmCall: vi.fn() }));
vi.mock('../stores/spaceStore', () => ({
  useSpaceStore: Object.assign(() => false, { getState: () => ({ channelToSpaceMap: new Map(), members: [], dmChannels: [], spaces: [] }) }),
}));
vi.mock('../api/client', async original => ({
  ...await original<typeof import('../api/client')>(),
  api: { livekit: { token: async () => ({ token: 'test', url: 'wss://example.invalid' }) } },
}));

import { setCameraSubscription, setStreamSubscription, useLiveKit } from './useLiveKit';
import { useVoiceStore } from '../stores/voiceStore';

/** What the viewer asked the SFU for, as the SDK keeps it on the publication. */
class Publication {
  wanted = false;
  isSubscribed = false;
  isMuted = false;
  track = undefined;
  videoQuality = VideoQuality.HIGH;
  constructor(readonly source: Track.Source) {}
  setSubscribed(wanted: boolean) { this.wanted = wanted; }
  // As the SDK: ignored while the track is not wanted.
  setVideoQuality(quality: VideoQuality) { if (this.wanted) this.videoQuality = quality; }
}

const BOB = 'bob:bob:session';
const { Camera, Microphone, ScreenShare, ScreenShareAudio } = Track.Source;
const store = () => useVoiceStore.getState();
let room: Room;
let bob: { identity: string; trackPublications: Map<string, Publication> };

function publish(source: Track.Source): Publication {
  const publication = new Publication(source);
  bob.trackPublications.set(source, publication);
  act(() => { room.emit(RoomEvent.TrackPublished, publication as never, bob as never); });
  return publication;
}
async function join(): Promise<void> {
  const { result } = renderHook(() => useLiveKit());
  await act(async () => { await result.current.connect('channel'); });
  room = result.current.room!;
  bob = {
    identity: BOB, trackPublications: new Map(),
    getTrackPublications() { return [...this.trackPublications.values()]; },
    getTrackPublication(source: Track.Source) { return this.trackPublications.get(source); },
    isMicrophoneEnabled: true, isCameraEnabled: true, isScreenShareEnabled: true, metadata: undefined,
  } as never;
  (room.remoteParticipants as Map<string, unknown>).set(BOB, bob);
}
function watch(): void {
  store().watchStream('bob');
  setStreamSubscription(room, BOB, true);
}

beforeEach(async () => {
  useVoiceStore.setState({ ...useVoiceStore.getInitialState(), unwatchedCameras: new Set(), watchingStreams: new Set() });
  await join();
  vi.spyOn(room.localParticipant, 'publishData').mockResolvedValue(undefined);
});
afterEach(() => { cleanup(); vi.restoreAllMocks(); });

describe('receiving video from others', () => {
  it('receives every camera and voice, and a share once it is watched', () => {
    const camera = publish(Camera), mic = publish(Microphone), share = publish(ScreenShare), sound = publish(ScreenShareAudio);
    expect([camera.wanted, mic.wanted, share.wanted, sound.wanted]).toEqual([true, true, false, false]);
    watch();
    expect([share.wanted, sound.wanted]).toEqual([true, true]);
  });

  it('keeps a camera the user stopped watching off when it is turned off and on again', () => {
    publish(Camera);
    store().unwatchCamera('bob');
    setCameraSubscription(room, BOB, false);

    const again = publish(Camera);
    expect(again.wanted).toBe(false);

    store().rewatchCamera('bob');
    setCameraSubscription(room, BOB, true);
    expect(again.wanted).toBe(true);
  });

  it('asks for the lowest camera layer in Data saver, never for a share, and goes back', () => {
    const camera = publish(Camera), share = publish(ScreenShare);
    watch();
    act(() => store().setReceiveVideoMode('saver'));
    expect([camera.videoQuality, share.videoQuality]).toEqual([VideoQuality.LOW, VideoQuality.HIGH]);
    expect(publish(Camera).videoQuality).toBe(VideoQuality.LOW);
    act(() => store().setReceiveVideoMode('normal'));
    expect(bob.trackPublications.get(Camera)!.videoQuality).toBe(VideoQuality.HIGH);
  });

  it('stops all video in Audio only and leaves every sound on', () => {
    const camera = publish(Camera), mic = publish(Microphone), share = publish(ScreenShare), sound = publish(ScreenShareAudio);
    watch();
    act(() => store().setReceiveVideoMode('audio'));
    expect([camera.wanted, share.wanted]).toEqual([false, false]);
    expect([mic.wanted, sound.wanted]).toEqual([true, true]);

    // What is published or watched from now on follows the mode too.
    expect(publish(Camera).wanted).toBe(false);
    setStreamSubscription(room, BOB, true);
    expect([share.wanted, sound.wanted]).toEqual([false, true]);
  });

  it('brings back what was watched after Audio only, and nothing else', () => {
    const share = publish(ScreenShare), sound = publish(ScreenShareAudio), camera = publish(Camera);
    store().unwatchCamera('bob');
    act(() => store().setReceiveVideoMode('audio'));
    act(() => store().setReceiveVideoMode('normal'));
    expect([share.wanted, sound.wanted, camera.wanted]).toEqual([false, false, false]);

    watch();
    act(() => store().setReceiveVideoMode('audio'));
    act(() => store().setReceiveVideoMode('normal'));
    expect([share.wanted, sound.wanted]).toEqual([true, true]);
  });
});
