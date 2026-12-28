import { beforeEach, describe, expect, it, vi } from 'vitest';
import { useAuthStore } from '../stores/authStore';
import { DEFAULT_STREAMING_LIMITS, useSettingsStore } from '../stores/settingsStore';
import { useUIStore } from '../stores/uiStore';
import { useVoiceStore } from '../stores/voiceStore';
import { testUser } from '../test/userFixtures';
import { endTrack, FakeCall, fakeStream, fakeTrack } from '../voice/testing';
import {
  buildScreenShareOptions, endScreenShare, isSoftwareH264, limitScreenShareBitrate, publishScreenShare,
  screenShareAudioEnded, stopScreenShare, updateScreenShare,
} from './screenShare';

const { broadcastVoiceStatus } = vi.hoisted(() => ({ broadcastVoiceStatus: vi.fn() }));
vi.mock('./voice', () => ({ broadcastVoiceStatus }));
vi.mock('../audio/AudioManager', () => ({ AudioManager: { getInstance: () => ({}) } }));

const CHROME = 'Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/140.0.0.0 Safari/537.36';
const alice = testUser();
const FULL_HD = { width: 1920, height: 1080 };

let call: FakeCall;
const store = () => useVoiceStore.getState();
const sent = () => call.send.producers.filter(({ source, closed }) => source === 'screen' && !closed);
const senderEncodings = () => sent()[0]!.rtpSender.parameters.encodings;

async function connect(): Promise<void> {
  call.ready();
  await vi.waitFor(() => expect(call.media.state).toBe('connected'));
}

beforeEach(() => {
  vi.clearAllMocks();
  vi.spyOn(navigator, 'userAgent', 'get').mockReturnValue(CHROME);
  useAuthStore.setState({ user: alice });
  useSettingsStore.setState({ streamingLimits: {
    ...DEFAULT_STREAMING_LIMITS, maxBitrateKbps: 20_000, allowedResolutions: [720, 1080, 1440, 'native'],
  } });
  useUIStore.setState({ toasts: [] });
  useVoiceStore.setState({
    ...useVoiceStore.getInitialState(),
    screenShareConfig: { height: 1080, fps: 60, mode: 'gaming', customBitrateKbps: null, shareAudio: true, codec: 'h264' },
  });
  call = new FakeCall();
});

describe('what a share is sent as', () => {
  it('keeps text sharp, and gives a game its frames', () => {
    expect(buildScreenShareOptions({ ...store().screenShareConfig, mode: 'text' }))
      .toMatchObject({ degradationPreference: 'maintain-resolution', contentHint: 'detail' });
    expect(buildScreenShareOptions(store().screenShareConfig))
      .toMatchObject({ degradationPreference: 'balanced', contentHint: 'motion' });
  });

  it('holds a live share, but not the preview, to the frame rate the computer can keep up with', () => {
    useVoiceStore.setState({ screenShareFpsCap: 30 });
    const live = buildScreenShareOptions(store().screenShareConfig, fakeTrack('video', FULL_HD));
    const preview = buildScreenShareOptions(store().screenShareConfig);

    expect(live.quality).toEqual({ maxBitrate: preview.quality.maxBitrate, maxFramerate: 30 });
    expect(preview.quality.maxFramerate).toBe(60);
  });

  it('scales the bitrate of a native share by the pixels that were captured', () => {
    const config = { ...store().screenShareConfig, height: 'native' as const };
    const small = buildScreenShareOptions(config, fakeTrack('video', { width: 1280, height: 720 }));
    const large = buildScreenShareOptions(config, fakeTrack('video', { width: 2560, height: 1440 }));
    expect(large.quality.maxBitrate).toBeGreaterThan(small.quality.maxBitrate);
  });

  it('names software encoding by its full layer', () => {
    expect(isSoftwareH264('SimulcastEncoderAdapter (OpenH264, MediaFoundationVideoEncodeAccelerator)')).toBe(false);
    expect(isSoftwareH264('OpenH264')).toBe(true);
    expect(isSoftwareH264(null)).toBe(false);
  });
});

describe('starting a share', () => {
  it('sends picture and sound, watches itself and says so', async () => {
    await connect();
    expect(await publishScreenShare(call.media, fakeStream(fakeTrack('video', FULL_HD), fakeTrack('audio')))).toBe(true);

    expect(call.send.producers.map(({ source }) => source)).toEqual(['screen', 'screen_audio']);
    expect(store()).toMatchObject({ isScreenSharing: true, screenShareAudio: 'published' });
    expect(store().watchingStreams.has(alice.id)).toBe(true);
  });

  it('sends a smaller size too, for whoever cannot take the full one', async () => {
    await connect();
    await publishScreenShare(call.media, fakeStream(fakeTrack('video', FULL_HD)));

    expect(call.asked('publish')[0]).toMatchObject({ source: 'screen', sizes: [960, 1920] });
  });

  it('starts nothing and stops the capture when the server refuses it', async () => {
    vi.spyOn(console, 'error').mockImplementation(() => {});
    await connect();
    call.reply = () => ({ error: 'not allowed' });
    const video = fakeTrack('video');

    expect(await publishScreenShare(call.media, fakeStream(video))).toBe(false);
    expect(video.readyState).toBe('ended');
    expect(store().isScreenSharing).toBe(false);
  });

  it('starts nothing with a capture that has ended meanwhile', async () => {
    const video = fakeTrack('video');
    video.stop();
    expect(await publishScreenShare(call.media, fakeStream(video))).toBe(false);
    expect(call.media.sending('screen')).toBeNull();
  });

  it('starts nothing when the call was left while it was starting', async () => {
    await connect();
    const video = fakeTrack('video');
    const starting = publishScreenShare(call.media, fakeStream(video));
    endScreenShare(call.media, { announce: false });

    expect(await starting).toBe(false);
    expect(video.readyState).toBe('ended');
    expect(store().isScreenSharing).toBe(false);
  });

  it('warns once when the processor has to encode H.264', async () => {
    vi.useFakeTimers();
    try {
      call.ready();
      await vi.advanceTimersByTimeAsync(1);
      await publishScreenShare(call.media, fakeStream(fakeTrack('video', FULL_HD)));
      vi.spyOn(call.media, 'statSources').mockReturnValue([{
        direction: 'send', source: 'screen', userId: null, media: null,
        getStats: async () => new Map([['a', { type: 'outbound-rtp', encoderImplementation: 'OpenH264' }]]) as unknown as RTCStatsReport,
      }]);
      const addToast = vi.spyOn(useUIStore.getState(), 'addToast');
      await vi.advanceTimersByTimeAsync(10_000);

      expect(addToast).toHaveBeenCalledOnce();
    } finally {
      vi.useRealTimers();
    }
  });
});

describe('changing a share while it runs', () => {
  it('takes a new quality without starting again', async () => {
    await connect();
    await publishScreenShare(call.media, fakeStream(fakeTrack('video', FULL_HD)));
    store().setScreenShareConfig({ fps: 30, customBitrateKbps: 4_000 });
    await updateScreenShare(call.media);

    expect(call.asked('publish')).toHaveLength(1);
    expect(senderEncodings().at(-1)).toMatchObject({ maxBitrate: 4_000_000, maxFramerate: 30 });
  });

  it('sends the same capture again with another codec, and viewers see one share', async () => {
    await connect();
    const video = fakeTrack('video', FULL_HD);
    await publishScreenShare(call.media, fakeStream(video));
    store().setScreenShareConfig({ codec: 'vp9' });
    await updateScreenShare(call.media);

    expect(call.asked('publish')).toHaveLength(2);
    expect(sent()).toHaveLength(1);
    expect(sent()[0]!.track).toBe(video);
    expect(video.readyState).toBe('live');
    expect(store().isScreenSharing).toBe(true);
  });

  it('ends the share when the new codec is refused', async () => {
    vi.spyOn(console, 'error').mockImplementation(() => {});
    await connect();
    await publishScreenShare(call.media, fakeStream(fakeTrack('video', FULL_HD)));
    broadcastVoiceStatus.mockClear();
    call.reply = (request) => (request.type === 'publish' ? { error: 'no' } : {});
    store().setScreenShareConfig({ codec: 'vp9' });
    await updateScreenShare(call.media);

    expect(store().isScreenSharing).toBe(false);
    expect(broadcastVoiceStatus).toHaveBeenCalledOnce();
  });

  it('holds back for a game until it is lifted, also through a new quality', async () => {
    await connect();
    expect(await limitScreenShareBitrate(2_000_000)).toBe(false);
    await publishScreenShare(call.media, fakeStream(fakeTrack('video', FULL_HD)));
    const full = senderEncodings().at(-1)!.maxBitrate;

    expect(await limitScreenShareBitrate(2_000_000)).toBe(true);
    store().setScreenShareConfig({ fps: 30 });
    await updateScreenShare(call.media);
    expect(senderEncodings().at(-1)).toMatchObject({ maxBitrate: 2_000_000, maxFramerate: 30 });

    store().setScreenShareConfig({ fps: 60 });
    await limitScreenShareBitrate(null);
    expect(senderEncodings().at(-1)).toMatchObject({ maxBitrate: full });
  });
});

describe('the end of a share', () => {
  it.each([
    ['the person stops it', () => stopScreenShare(call.media)],
    ['the system stops it', () => endTrack(call.media.sending('screen')!)],
    ['the server does not take it any more', () => endScreenShare(call.media)],
  ])('is complete and told once when %s', async (_, stop) => {
    const video = fakeTrack('video');
    const audio = fakeTrack('audio');
    await publishScreenShare(call.media, fakeStream(video, audio));
    expect(store().watchingStreams.has(alice.id)).toBe(true);
    broadcastVoiceStatus.mockClear();
    stop();

    expect([video.readyState, audio.readyState]).toEqual(['ended', 'ended']);
    expect([call.media.sending('screen'), call.media.sending('screen_audio')]).toEqual([null, null]);
    expect(store()).toMatchObject({ isScreenSharing: false, screenShareAudio: null });
    expect(store().watchingStreams.has(alice.id)).toBe(false);
    expect(broadcastVoiceStatus).toHaveBeenCalledOnce();
  });

  it('is not told when the whole call ends, which says it already', async () => {
    await publishScreenShare(call.media, fakeStream(fakeTrack('video')));
    broadcastVoiceStatus.mockClear();
    endScreenShare(call.media, { announce: false });
    expect(broadcastVoiceStatus).not.toHaveBeenCalled();
  });

  it('leaves the share of another call alone', async () => {
    await publishScreenShare(call.media, fakeStream(fakeTrack('video')));
    stopScreenShare(new FakeCall().media);
    expect(store().isScreenSharing).toBe(true);
    stopScreenShare(call.media);
  });

  it('is only of the sound when the sound ends', async () => {
    const audio = fakeTrack('audio');
    await publishScreenShare(call.media, fakeStream(fakeTrack('video'), audio));
    endTrack(audio);
    screenShareAudioEnded(call.media);

    expect(store()).toMatchObject({ isScreenSharing: true, screenShareAudio: 'unavailable' });
    expect(call.media.sending('screen_audio')).toBeNull();
    stopScreenShare(call.media);
  });
});

it('reads settings of before there was a choice of codecs as VP9, and keeps a later choice', async () => {
  localStorage.setItem('veyvox-voice-settings', JSON.stringify({
    version: 13,
    state: { screenShareConfig: { height: 1080, fps: 30, mode: 'text', customBitrateKbps: null, shareAudio: false } },
  }));
  await useVoiceStore.persist.rehydrate();
  expect(store().screenShareConfig.codec).toBe('vp9');

  store().setScreenShareConfig({ codec: 'h264' });
  await useVoiceStore.persist.rehydrate();
  expect(store().screenShareConfig.codec).toBe('h264');
});
