import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { AudioPresets, BackupCodecPolicy, LocalVideoTrack, Track } from 'livekit-client';
import { useVoiceStore } from '../stores/voiceStore';
import { useUIStore } from '../stores/uiStore';
import i18n from '../i18n';
import {
  applyOverdrive,
  limitScreenShareBitrate,
  buildScreenShareOptions,
  isSoftwareH264,
  CAMERA_OVERDRIVE,
  CAMERA_PRESET,
  getPublishedScreenShareCodec,
  getRequestedPublishedScreenShareCodec,
  needsScreenShareRepublish,
  publishScreenShare,
  resolveNativeOverdrive,
  stageScreenCapture,
  stopScreenShare,
} from './screenShare';

const sdp = vi.hoisted(() => ({ activate: vi.fn(), deactivate: vi.fn() }));
const internals = vi.hoisted(() => ({ getPublisherPC: vi.fn(), getMediaStreamTrack: vi.fn() }));
const host = vi.hoisted(() => ({ overrides: null as Record<string, number> | null }));
vi.mock('./hwOverdrive', () => sdp);
vi.mock('../audio/AudioManager', () => ({
  AudioManager: { getInstance: () => ({ setInputVolume: vi.fn() }) },
}));
vi.mock('../stores/settingsStore', () => ({
  getStreamingLimits: () => ({
    minBitrateKbps: 500,
    maxBitrateKbps: 20_000,
    allowCustomBitrate: true,
    bitrateMatrixOverrides: host.overrides,
    allowedResolutions: [540, 720, 1080, 1440, 2160, 'native'],
    allowedFramerates: [30, 45, 60, 75, 90, 120],
  }),
}));
vi.mock('./livekitInternals', async importOriginal => ({
  ...await importOriginal<typeof import('./livekitInternals')>(),
  ...internals,
}));

type FakeTrack = {
  kind: 'video' | 'audio';
  readyState: 'live';
  contentHint: string;
  stop: ReturnType<typeof vi.fn>;
};

function makeTrack(kind: FakeTrack['kind']): FakeTrack {
  return { kind, readyState: 'live', contentHint: '', stop: vi.fn() };
}

function makeVideoTrack(id = 'screen-video') {
  return {
    ...makeTrack('video'),
    id,
    applyConstraints: vi.fn().mockResolvedValue(undefined),
    getSettings: vi.fn(() => ({ width: 2560, height: 1440 })),
  };
}

function makeStream(video = makeTrack('video'), audio?: FakeTrack) {
  const tracks = [video, ...(audio ? [audio] : [])];
  return {
    getTracks: () => tracks,
    getVideoTracks: () => [video],
    getAudioTracks: () => audio ? [audio] : [],
  } as unknown as MediaStream;
}

function fakeRoom() {
  return {
    localParticipant: {
      publishTrack: vi.fn().mockResolvedValue({}),
      unpublishTrack: vi.fn().mockResolvedValue(undefined),
      getTrackPublication: vi.fn(),
      getTrackPublications: vi.fn(() => []),
    },
  } as any;
}

function attachPublishedSender(
  room: ReturnType<typeof fakeRoom>,
  video: ReturnType<typeof makeVideoTrack>,
  reports: Array<[string, Record<string, unknown>]>,
) {
  const publicationTrack = { mediaStreamTrack: video };
  const publication = { source: Track.Source.ScreenShare, track: publicationTrack };
  room.localParticipant.getTrackPublications.mockReturnValue([publication]);
  const sender = {
    track: { id: video.id },
    getParameters: vi.fn(() => ({ encodings: [{ active: true }] })),
    setParameters: vi.fn().mockResolvedValue(undefined),
    getStats: vi.fn().mockResolvedValue(new Map(reports)),
  };
  internals.getPublisherPC.mockReturnValue({ getSenders: vi.fn(() => [sender]) });
  internals.getMediaStreamTrack.mockImplementation((track) => track.mediaStreamTrack);
  return sender;
}

beforeEach(() => {
  vi.useFakeTimers();
  vi.clearAllMocks();
  vi.stubGlobal('RTCRtpSender', { getCapabilities: () => ({ codecs: [{ mimeType: 'video/H265' }, { mimeType: 'video/VP9' }] }) });
  internals.getPublisherPC.mockReturnValue(null);
  internals.getMediaStreamTrack.mockReturnValue(null);
  host.overrides = null;
  localStorage.clear();
  useVoiceStore.setState({
    ...useVoiceStore.getInitialState(),
    screenShareConfig: {
      height: 1440,
      fps: 60,
      mode: 'gaming',
      customBitrateKbps: 18_000,
      shareAudio: true,
      codec: 'vp9',
    },
  });
});

afterEach(() => {
  vi.clearAllTimers();
  vi.useRealTimers();
  vi.unstubAllGlobals();
});

describe('screen-share media options', () => {
  it('recommends a higher ceiling for H.264 without reducing the existing HEVC and VP9 ceilings', () => {
    const base = { ...useVoiceStore.getState().screenShareConfig, height: 1080, customBitrateKbps: null };
    const vp9 = buildScreenShareOptions({ ...base, codec: 'vp9' });
    const hevc = buildScreenShareOptions({ ...base, codec: 'h265' });
    const h264 = buildScreenShareOptions({ ...base, codec: 'h264' });
    expect(vp9.publish.videoEncoding.maxBitrate).toBe(8_000_000);
    expect(hevc.publish.videoEncoding.maxBitrate).toBe(8_000_000);
    expect(hevc.publish.backupCodec?.encoding).toMatchObject({ maxBitrate: 10_000_000, maxFramerate: 60 });
    expect(h264.publish.videoEncoding.maxBitrate).toBe(10_000_000);
    vi.stubGlobal('RTCRtpSender', { getCapabilities: () => ({ codecs: [] }) });
    expect(buildScreenShareOptions({ ...base, codec: 'h265' }).publish.videoEncoding.maxBitrate).toBe(10_000_000);
  });

  it('preserves absolute admin overrides and clamps custom values for both HEVC and its backup', () => {
    const base = { ...useVoiceStore.getState().screenShareConfig, codec: 'h265' as const, height: 1080, customBitrateKbps: null };
    host.overrides = { '1080_60': 9_000 };
    const override = buildScreenShareOptions(base).publish;
    expect(override.videoEncoding.maxBitrate).toBe(9_000_000);
    expect(override.backupCodec?.encoding.maxBitrate).toBe(9_000_000);
    const custom = buildScreenShareOptions({ ...base, customBitrateKbps: 23_000 }).publish;
    expect(custom.videoEncoding.maxBitrate).toBe(20_000_000);
    expect(custom.backupCodec?.encoding.maxBitrate).toBe(20_000_000);
  });

  it('fits both native codec ceilings to the actual source size and instance bounds', () => {
    const config = { ...useVoiceStore.getState().screenShareConfig, height: 'native' as const, codec: 'h265' as const, customBitrateKbps: null };
    const options = buildScreenShareOptions(config);
    const video = makeVideoTrack() as unknown as MediaStreamTrack;
    resolveNativeOverdrive(video, config, options);
    expect(options.publish.videoEncoding.maxBitrate).toBe(14_000_000);
    expect(options.publish.backupCodec?.encoding.maxBitrate).toBe(18_000_000);
    expect(options.overdrive).toMatchObject({
      maxBitrate: 14_000_000, backup: { codec: 'h264', encoding: { maxBitrate: 18_000_000 } },
    });
  });

  it('ignores encoder stats that arrive after a codec republish of the same capture', async () => {
    useVoiceStore.getState().setScreenShareConfig({ codec: 'h265' });
    const room = fakeRoom();
    const video = makeVideoTrack();
    const sender = attachPublishedSender(room, video, []);
    let resolveOld!: (reports: Map<string, Record<string, unknown>>) => void;
    const oldStats = new Promise<Map<string, Record<string, unknown>>>((resolve) => { resolveOld = resolve; });
    const vp9Stats = new Map([
      ['codec-vp9', { id: 'codec-vp9', type: 'codec', mimeType: 'video/VP9' }],
      ['send-vp9', { type: 'outbound-rtp', kind: 'video', codecId: 'codec-vp9', bytesSent: 100 }],
    ]);
    sender.getStats.mockReturnValueOnce(oldStats).mockResolvedValue(vp9Stats);
    const addToast = vi.spyOn(useUIStore.getState(), 'addToast');
    await publishScreenShare(room, makeStream(video));
    useVoiceStore.getState().setScreenShareConfig({ codec: 'vp9' });
    await publishScreenShare(room, makeStream(video));
    await vi.advanceTimersByTimeAsync(0);
    expect(getPublishedScreenShareCodec()).toBe('vp9');

    resolveOld(new Map([
      ['codec-h264', { id: 'codec-h264', type: 'codec', mimeType: 'video/H264' }],
      ['send-h264', {
        type: 'outbound-rtp', kind: 'video', codecId: 'codec-h264', bytesSent: 5000, encoderImplementation: 'OpenH264',
      }],
    ]));
    await vi.advanceTimersByTimeAsync(0);
    expect(getPublishedScreenShareCodec()).toBe('vp9');
    expect(addToast).not.toHaveBeenCalled();
  });

  it('keeps distinct ceilings for HEVC and H.264 senders and cached encodings after a live quality change', async () => {
    useVoiceStore.getState().setScreenShareConfig({ codec: 'h265', height: 1080, customBitrateKbps: null });
    const room = fakeRoom();
    const video = makeVideoTrack();
    const backupVideo = makeVideoTrack('h264-backup');
    const primaryEncodings: RTCRtpEncodingParameters[] = [{ active: true, maxBitrate: 18_000_000, maxFramerate: 60 }];
    const backupEncodings: RTCRtpEncodingParameters[] = [{ active: true, maxBitrate: 18_000_000, maxFramerate: 60 }];
    const track = Object.assign(Object.create(LocalVideoTrack.prototype) as LocalVideoTrack, {
      _mediaStreamTrack: video,
      addSimulcastTrack: vi.fn(),
      setDegradationPreference: vi.fn().mockResolvedValue(undefined),
      encodings: primaryEncodings,
      publishOptions: { videoCodec: 'h265', screenShareEncoding: { maxBitrate: 18_000_000, maxFramerate: 60 } },
      simulcastCodecs: new Map([['h264', { mediaStreamTrack: backupVideo, encodings: backupEncodings }]]),
    });
    room.localParticipant.getTrackPublications.mockReturnValue([{ source: Track.Source.ScreenShare, track }]);
    const primary = {
      track: { id: video.id }, getParameters: () => ({ encodings: [{ active: false }] }),
      setParameters: vi.fn().mockResolvedValue(undefined),
    };
    const backup = {
      track: { id: backupVideo.id }, getParameters: () => ({ encodings: [{ active: true }] }),
      setParameters: vi.fn().mockResolvedValue(undefined),
    };
    internals.getPublisherPC.mockReturnValue({ getSenders: () => [primary, backup] });
    internals.getMediaStreamTrack.mockImplementation((value) => value.mediaStreamTrack);

    expect(await applyOverdrive(room, Track.Source.ScreenShare,
      buildScreenShareOptions(useVoiceStore.getState().screenShareConfig).overdrive)).toBe(true);

    expect(backup.setParameters).toHaveBeenCalledWith(expect.objectContaining({
      encodings: [expect.objectContaining({ active: true, maxBitrate: 10_000_000, maxFramerate: 60, priority: 'low' })],
    }));
    expect(primary.setParameters).toHaveBeenCalledWith(expect.objectContaining({
      encodings: [expect.objectContaining({ active: false, maxBitrate: 8_000_000, maxFramerate: 60 })],
    }));
    expect(primaryEncodings[0]?.maxBitrate).toBe(8_000_000);
    expect(backupEncodings[0]?.maxBitrate).toBe(10_000_000);
    expect(track.publishOptions?.screenShareEncoding?.maxBitrate).toBe(8_000_000);
    expect(track.publishOptions?.backupCodec).toMatchObject({ codec: 'h264', encoding: { maxBitrate: 10_000_000 } });
    const primaryCache = track.publishOptions!.screenShareEncoding!;
    // SDK 2.23 returns the exact screenShareEncoding object in the array
    // handed to addSimulcastTrack for a late screen-share backup.
    const later: RTCRtpEncodingParameters[] = [primaryCache];
    track.addSimulcastTrack('h264', later);
    expect(later[0]).toMatchObject({ maxBitrate: 10_000_000, maxFramerate: 60 });
    expect(later[0]).not.toBe(primaryCache);
    expect(track.publishOptions?.screenShareEncoding).toMatchObject({ maxBitrate: 8_000_000, maxFramerate: 60 });
  });

  it('keeps the VP8 backup reduced on creation and on a live quality update', async () => {
    useVoiceStore.getState().setScreenShareConfig({ codec: 'auto', height: 1080, fps: 60, customBitrateKbps: null });
    const room = fakeRoom();
    const screen = makeVideoTrack(), vp8 = makeVideoTrack('vp8-backup');
    const backupEncodings: RTCRtpEncodingParameters[] = [{ active: true, maxBitrate: 10_000_000, maxFramerate: 60 }];
    const sender = {
      track: { id: vp8.id }, getParameters: () => ({ encodings: [{ active: true }] }),
      setParameters: vi.fn().mockResolvedValue(undefined),
    };
    const track = Object.assign(Object.create(LocalVideoTrack.prototype) as LocalVideoTrack, {
      _mediaStreamTrack: screen, addSimulcastTrack: vi.fn(), applyEncodingsToSender: vi.fn(),
      setDegradationPreference: vi.fn().mockResolvedValue(undefined),
      publishOptions: { videoCodec: 'h264', screenShareEncoding: { maxBitrate: 10_000_000, maxFramerate: 60, priority: 'low' } },
      simulcastCodecs: new Map([['vp8', { mediaStreamTrack: vp8, sender, encodings: backupEncodings }]]),
    });
    room.localParticipant.getTrackPublications.mockReturnValue([{ source: Track.Source.ScreenShare, track }]);
    internals.getPublisherPC.mockReturnValue({ getSenders: () => [sender] });
    internals.getMediaStreamTrack.mockImplementation((value) => value.mediaStreamTrack);
    expect(await applyOverdrive(room, Track.Source.ScreenShare,
      buildScreenShareOptions(useVoiceStore.getState().screenShareConfig).overdrive)).toBe(true);
    expect(backupEncodings[0]).toMatchObject({ maxBitrate: 5_000_000, maxFramerate: 30 });
    expect(sender.setParameters).toHaveBeenCalledWith(expect.objectContaining({
      encodings: [expect.objectContaining({ maxBitrate: 5_000_000, maxFramerate: 30 })],
    }));
    const primary = track.publishOptions!.screenShareEncoding!;
    const late: RTCRtpEncodingParameters[] = [primary];
    track.addSimulcastTrack('vp8', late);
    expect(late[0]).toMatchObject({ maxBitrate: 5_000_000, maxFramerate: 30 });
    const resized: RTCRtpEncodingParameters[] = [primary];
    const sdk = track as unknown as { applyEncodingsToSender: (sender: unknown, encodings: RTCRtpEncodingParameters[]) => void };
    sdk.applyEncodingsToSender(sender, resized);
    expect(resized[0]).toMatchObject({ maxBitrate: 5_000_000, maxFramerate: 30 });
    expect(primary).toMatchObject({ maxBitrate: 10_000_000, maxFramerate: 60 });
  });

  it('applies the advertised host codec ceiling without rewriting HEVC or republishing on a quality-only edit', async () => {
    useVoiceStore.getState().setScreenShareConfig({ codec: 'h265', height: 1080, fps: 60, customBitrateKbps: null });
    const room = fakeRoom();
    room.localParticipant.enabledPublishVideoCodecs = [{ mime: 'video/H264' }];
    const video = makeVideoTrack();
    const sender = attachPublishedSender(room, video, []);
    expect(await publishScreenShare(room, makeStream(video))).toBe(true);
    expect(room.localParticipant.publishTrack).toHaveBeenCalledWith(video, expect.objectContaining({
      videoCodec: 'h264', screenShareEncoding: expect.objectContaining({ maxBitrate: 10_000_000 }),
    }));
    await vi.advanceTimersByTimeAsync(0);
    expect(sender.setParameters).toHaveBeenCalledWith(expect.objectContaining({
      encodings: [expect.objectContaining({ maxBitrate: 10_000_000, maxFramerate: 60 })],
    }));
    useVoiceStore.getState().setScreenShareConfig({ height: 1440 });
    const updated = buildScreenShareOptions(useVoiceStore.getState().screenShareConfig, room);
    expect(updated.overdrive.maxBitrate).toBe(18_000_000);
    expect(needsScreenShareRepublish(updated.publish)).toBe(false);
    expect(useVoiceStore.getState().screenShareConfig.codec).toBe('h265');
  });

  it('recommends H.264 rates if the host cannot use the local VP9 fallback, and never starts Auto on an HEVC-only host', async () => {
    vi.stubGlobal('RTCRtpSender', { getCapabilities: () => ({ codecs: [{ mimeType: 'video/H265' }, { mimeType: 'video/H264' }] }) });
    useVoiceStore.getState().setScreenShareConfig({ codec: 'vp9', height: 1080, fps: 60, customBitrateKbps: null });
    const room = fakeRoom();
    room.localParticipant.enabledPublishVideoCodecs = [{ mime: 'video/H264' }, { mime: 'video/VP9' }];
    const options = buildScreenShareOptions(useVoiceStore.getState().screenShareConfig, room);
    expect(options.publish).toMatchObject({ videoCodec: 'h264', videoEncoding: { maxBitrate: 10_000_000 } });
    expect(useVoiceStore.getState().screenShareConfig.codec).toBe('vp9');
    useVoiceStore.getState().setScreenShareConfig({ codec: 'auto' });
    room.localParticipant.enabledPublishVideoCodecs = [{ mime: 'video/H265' }];
    const video = makeVideoTrack();
    expect(await publishScreenShare(room, makeStream(video))).toBe(false);
    expect(room.localParticipant.publishTrack).not.toHaveBeenCalled();
    expect(video.stop).toHaveBeenCalledOnce();
    expect(useVoiceStore.getState().screenShareConfig.codec).toBe('auto');
  });

  it('inspects the active cloned H.264 sender after HEVC regression instead of the paused primary', async () => {
    useVoiceStore.getState().setScreenShareConfig({ codec: 'h265' });
    const room = fakeRoom();
    const video = makeVideoTrack();
    const primary = attachPublishedSender(room, video, [
      ['codec-hevc', { id: 'codec-hevc', type: 'codec', mimeType: 'video/H265' }],
      ['send-hevc', { type: 'outbound-rtp', kind: 'video', codecId: 'codec-hevc', bytesSent: 50_000 }],
    ]);
    primary.getParameters.mockReturnValue({ encodings: [{ active: false }] });
    room.localParticipant.getTrackPublications.mockReturnValue([{
      source: Track.Source.ScreenShare,
      track: { mediaStreamTrack: video, simulcastCodecs: new Map([['h264', { mediaStreamTrack: { id: 'backup' } }]]) },
    }]);
    const backup = {
      track: { id: 'backup' },
      getParameters: () => ({ encodings: [{ active: true }] }),
      getStats: vi.fn().mockResolvedValue(new Map([
        ['codec-h264', { id: 'codec-h264', type: 'codec', mimeType: 'video/H264' }],
        ['send-h264', {
          type: 'outbound-rtp', kind: 'video', codecId: 'codec-h264', bytesSent: 100,
          encoderImplementation: 'OpenH264',
        }],
      ])),
      setParameters: vi.fn().mockResolvedValue(undefined),
    };
    internals.getPublisherPC.mockReturnValue({ getSenders: () => [primary, backup] });
    const addToast = vi.spyOn(useUIStore.getState(), 'addToast');

    await publishScreenShare(room, makeStream(video));
    await vi.advanceTimersByTimeAsync(0);

    expect(getRequestedPublishedScreenShareCodec()).toBe('h265');
    expect(getPublishedScreenShareCodec()).toBe('h264');
    expect(addToast).toHaveBeenCalledWith(i18n.t('voice:streamSettings.softwareH264Fallback'), 'warning', 8000);
    expect(sdp.activate).not.toHaveBeenCalled();
  });

  it('retries HEVC encoder inspection while implementation stats are unavailable', async () => {
    useVoiceStore.getState().setScreenShareConfig({ codec: 'h265' });
    const room = fakeRoom();
    const video = makeVideoTrack();
    const reports = (implementation?: string) => new Map([
      ['codec-hevc', { id: 'codec-hevc', type: 'codec', mimeType: 'video/H265' }],
      ['send-hevc', {
        type: 'outbound-rtp', kind: 'video', codecId: 'codec-hevc', bytesSent: 100,
        ...(implementation ? { encoderImplementation: implementation } : {}),
      }],
    ]);
    const sender = attachPublishedSender(room, video, []);
    sender.getStats.mockResolvedValueOnce(reports()).mockResolvedValue(reports('PlatformEncoder'));

    await publishScreenShare(room, makeStream(video));
    await vi.advanceTimersByTimeAsync(0);
    expect(sender.getStats).toHaveBeenCalledOnce();
    await vi.advanceTimersByTimeAsync(1000);
    expect(sender.getStats).toHaveBeenCalledTimes(2);
    await vi.advanceTimersByTimeAsync(7000);
    expect(sender.getStats).toHaveBeenCalledTimes(2);
  });

  it('does not warn about an inactive software backup while HEVC is sending', async () => {
    useVoiceStore.getState().setScreenShareConfig({ codec: 'h265' });
    const room = fakeRoom();
    const video = makeVideoTrack();
    attachPublishedSender(room, video, [
      ['codec-hevc', { id: 'codec-hevc', type: 'codec', mimeType: 'video/H265' }],
      ['codec-h264', { id: 'codec-h264', type: 'codec', mimeType: 'video/H264' }],
      ['send-hevc', { type: 'outbound-rtp', kind: 'video', codecId: 'codec-hevc', bytesSent: 100, encoderImplementation: 'PlatformEncoder' }],
      ['send-h264', { type: 'outbound-rtp', kind: 'video', codecId: 'codec-h264', bytesSent: 0, active: false, encoderImplementation: 'OpenH264' }],
    ]);
    const addToast = vi.spyOn(useUIStore.getState(), 'addToast');
    await publishScreenShare(room, makeStream(video));
    await vi.advanceTimersByTimeAsync(0);
    expect(getPublishedScreenShareCodec()).toBe('h265');
    expect(addToast).not.toHaveBeenCalled();
  });

  it('publishes supported HEVC with single-codec H.264 regression and full fallback quality ceilings', async () => {
    useVoiceStore.getState().setScreenShareConfig({ codec: 'h265' });
    const options = buildScreenShareOptions(useVoiceStore.getState().screenShareConfig);
    expect(options.publish.videoCodec).toBe('h265');
    expect(options.publish.videoEncoding).toEqual({ maxBitrate: 18_000_000, maxFramerate: 60, priority: 'low' });
    expect(options.publish.backupCodec).toEqual({
      codec: 'h264', encoding: { maxBitrate: 18_000_000, maxFramerate: 60, priority: 'low' },
    });
    expect(options.publish.backupCodecPolicy).toBe(BackupCodecPolicy.REGRESSION);
    const room = fakeRoom();
    const video = makeVideoTrack();
    attachPublishedSender(room, video, [
      ['codec-hevc', { id: 'codec-hevc', type: 'codec', mimeType: 'video/H265' }],
      ['send-hevc', {
        type: 'outbound-rtp', kind: 'video', codecId: 'codec-hevc', bytesSent: 500,
        encoderImplementation: 'PlatformEncoder',
      }],
    ]);

    await publishScreenShare(room, makeStream(video));
    await vi.advanceTimersByTimeAsync(0);

    expect(room.localParticipant.publishTrack).toHaveBeenCalledWith(video, expect.objectContaining({
      videoCodec: 'h265',
      screenShareEncoding: options.publish.videoEncoding,
      backupCodec: options.publish.backupCodec,
      backupCodecPolicy: BackupCodecPolicy.REGRESSION,
    }));
    expect(getRequestedPublishedScreenShareCodec()).toBe('h265');
    expect(getPublishedScreenShareCodec()).toBe('h265');
    expect(sdp.activate).not.toHaveBeenCalled();
    expect(sdp.deactivate).not.toHaveBeenCalled();
    expect(CAMERA_PRESET.codec).toBe('h264');
  });

  it('uses effective H.264 on an unsupported device while preserving the saved HEVC preference', async () => {
    vi.stubGlobal('RTCRtpSender', { getCapabilities: () => ({ codecs: [{ mimeType: 'video/H264' }] }) });
    useVoiceStore.getState().setScreenShareConfig({ codec: 'h265' });
    const room = fakeRoom();
    const video = makeVideoTrack();
    attachPublishedSender(room, video, [
      ['codec-h264', { id: 'codec-h264', type: 'codec', mimeType: 'video/H264' }],
      ['send-h264', {
        type: 'outbound-rtp', kind: 'video', codecId: 'codec-h264', bytesSent: 100,
        encoderImplementation: 'PlatformEncoder',
      }],
    ]);

    await publishScreenShare(room, makeStream(video));
    await vi.advanceTimersByTimeAsync(0);

    expect(room.localParticipant.publishTrack).toHaveBeenCalledWith(video, expect.objectContaining({ videoCodec: 'h264' }));
    expect(getRequestedPublishedScreenShareCodec()).toBe('h264');
    expect(getPublishedScreenShareCodec()).toBe('h264');
    expect(useVoiceStore.getState().screenShareConfig.codec).toBe('h265');
    expect(sdp.activate).toHaveBeenCalledOnce();
    expect(sdp.deactivate).toHaveBeenCalledOnce();
  });

  it('publishes camera, screen and backup video below microphone priority from the first negotiation', () => {
    const options = buildScreenShareOptions(useVoiceStore.getState().screenShareConfig);

    expect(CAMERA_PRESET.encoding).toHaveProperty('priority', 'low');
    expect(options.publish.videoEncoding).toHaveProperty('priority', 'low');
    expect(options.publish.backupCodec?.encoding).toHaveProperty('priority', 'low');
  });

  it('restores normal video priority on a single screen encoding without lowering its quality ceiling', async () => {
    const room = fakeRoom();
    const video = makeVideoTrack();
    const sender = attachPublishedSender(room, video, []);
    sender.getParameters.mockReturnValue({ encodings: [{
      active: true, priority: 'high', networkPriority: 'high', maxBitrate: 1_000_000,
    }] } as RTCRtpSendParameters);

    const options = buildScreenShareOptions(useVoiceStore.getState().screenShareConfig);
    expect(await applyOverdrive(room, Track.Source.ScreenShare, options.overdrive)).toBe(true);
    expect(sender.setParameters).toHaveBeenCalledWith(expect.objectContaining({
      encodings: [{
        active: true,
        priority: 'low',
        networkPriority: 'low',
        maxBitrate: 18_000_000,
        maxFramerate: 60,
      }],
    }));
  });

  it.each([Track.Source.Camera, Track.Source.ScreenShare])(
    'updates %s simulcast priority only on encoding zero and quality only on the highest layer',
    async (source) => {
      const room = fakeRoom();
      const video = makeVideoTrack();
      room.localParticipant.getTrackPublications.mockReturnValue([
        { source, track: { mediaStreamTrack: video } },
      ]);
      const encodings: RTCRtpEncodingParameters[] = [
        { rid: 'q', active: true, priority: 'low', networkPriority: 'low', maxBitrate: 100_000, scaleResolutionDownBy: 4 },
        { rid: 'h', active: true, priority: 'low', networkPriority: 'low', maxBitrate: 400_000, scaleResolutionDownBy: 2 },
        { rid: 'f', active: true, priority: 'low', networkPriority: 'low', maxBitrate: 1_000_000, scaleResolutionDownBy: 1 },
      ];
      const sender = {
        track: { id: video.id },
        getParameters: vi.fn(() => ({ encodings: encodings.map((encoding) => ({ ...encoding })) })),
        setParameters: vi.fn(async (parameters: RTCRtpSendParameters) => {
          // Chromium rejects changing sender-wide priority on non-first encodings.
          if (parameters.encodings.slice(1).some((encoding) =>
            encoding.priority !== 'low' || encoding.networkPriority !== 'low')) {
            throw new DOMException('Attempted to set an unimplemented parameter', 'OperationError');
          }
        }),
      };
      const microphone = { track: { id: 'microphone' }, setParameters: vi.fn() };
      internals.getPublisherPC.mockReturnValue({ getSenders: () => [microphone, sender] });
      internals.getMediaStreamTrack.mockImplementation((track) => track.mediaStreamTrack);
      vi.spyOn(console, 'warn').mockImplementation(() => {});
      const options = source === Track.Source.Camera
        ? CAMERA_OVERDRIVE
        : buildScreenShareOptions(useVoiceStore.getState().screenShareConfig).overdrive;

      expect(await applyOverdrive(room, source, options)).toBe(true);
      expect(sender.setParameters).toHaveBeenCalledWith(expect.objectContaining({
        encodings: [
          encodings[0],
          encodings[1],
          { ...encodings[2], maxBitrate: options.maxBitrate, maxFramerate: options.maxFramerate },
        ],
        degradationPreference: options.degradationPreference,
      }));
      expect(microphone.setParameters).not.toHaveBeenCalled();
      expect(sender.getParameters().encodings).toEqual(encodings);
    },
  );

  describe('on desktop Chromium', () => {
    beforeEach(() => {
      vi.spyOn(navigator, 'userAgent', 'get').mockReturnValue('Mozilla/5.0 (Windows NT 10.0) Chrome/140.0.0.0 Safari/537.36');
    });
    afterEach(() => { vi.restoreAllMocks(); });

    it('publishes an H.264 share with one lighter layer, and a VP9 share without', async () => {
      const room = fakeRoom();
      useVoiceStore.getState().setScreenShareConfig({ codec: 'h264' });
      await publishScreenShare(room, makeStream(makeVideoTrack()));
      const options = room.localParticipant.publishTrack.mock.calls[0]![1];
      expect(options.simulcast).toBe(true);
      expect(options.screenShareSimulcastLayers).toHaveLength(1);
      expect(options.screenShareSimulcastLayers[0]).toMatchObject({ encoding: { maxBitrate: 1_500_000, maxFramerate: 30, priority: 'low' } });

      room.localParticipant.publishTrack.mockClear();
      useVoiceStore.getState().setScreenShareConfig({ codec: 'vp9' });
      await publishScreenShare(room, makeStream(makeVideoTrack()));
      expect(room.localParticipant.publishTrack.mock.calls[0]![1].simulcast).toBe(false);
    });
  });

  it('keeps the lighter layer in step with a live quality change', async () => {
    const room = fakeRoom();
    const video = { ...makeVideoTrack(), getSettings: () => ({ width: 1280, height: 720 }) };
    room.localParticipant.getTrackPublications.mockReturnValue([
      { source: Track.Source.ScreenShare, track: { mediaStreamTrack: video } },
    ]);
    const sender = {
      track: video,
      getParameters: () => ({ encodings: [
        { rid: 'q', active: true, maxBitrate: 1_500_000, maxFramerate: 30, scaleResolutionDownBy: 4 },
        { rid: 'h', active: true, maxBitrate: 20_000_000, maxFramerate: 60, scaleResolutionDownBy: 1 },
      ] }),
      setParameters: vi.fn(),
    };
    internals.getPublisherPC.mockReturnValue({ getSenders: () => [sender] });
    internals.getMediaStreamTrack.mockImplementation((track) => track.mediaStreamTrack);
    await applyOverdrive(room, Track.Source.ScreenShare, { maxBitrate: 4_000_000, maxFramerate: 30, degradationPreference: 'balanced' });
    expect(sender.setParameters).toHaveBeenCalledWith(expect.objectContaining({ encodings: [
      expect.objectContaining({ maxBitrate: 1_000_000, maxFramerate: 30, scaleResolutionDownBy: 2 }),
      expect.objectContaining({ maxBitrate: 4_000_000, maxFramerate: 30, scaleResolutionDownBy: 1 }),
    ] }));
  });

  it('holds a live share under the limit a game asks for, also through a quality change, until it is lifted', async () => {
    const room = fakeRoom();
    const video = { id: 'video', getSettings: () => ({ width: 1920, height: 1080 }) };
    const publication = { source: Track.Source.ScreenShare, track: { mediaStreamTrack: video } };
    room.localParticipant.getTrackPublications.mockReturnValue([publication]);
    const getTrackPublication = vi.fn<() => unknown>(() => publication);
    Object.assign(room.localParticipant, { getTrackPublication });
    const sender = {
      track: video,
      getParameters: () => ({ encodings: [{ active: true, maxBitrate: 1, maxFramerate: 1 }] }),
      setParameters: vi.fn(),
    };
    internals.getPublisherPC.mockReturnValue({ getSenders: () => [sender] });
    internals.getMediaStreamTrack.mockImplementation((track) => track.mediaStreamTrack);
    const bitrate = () => sender.setParameters.mock.lastCall![0].encodings[0].maxBitrate;
    const chosen = { maxBitrate: 4_000_000, maxFramerate: 30, degradationPreference: 'balanced' as const };

    await applyOverdrive(room, Track.Source.ScreenShare, chosen);
    expect(await limitScreenShareBitrate(room, 600_000)).toBe(true);
    expect(bitrate()).toBe(600_000);
    await applyOverdrive(room, Track.Source.ScreenShare, { ...chosen, maxBitrate: 8_000_000 });
    expect(bitrate()).toBe(600_000);
    await limitScreenShareBitrate(room, null);
    expect(bitrate()).toBe(8_000_000);

    getTrackPublication.mockReturnValue(undefined);
    expect(await limitScreenShareBitrate(room, 600_000)).toBe(false);
    await applyOverdrive(room, Track.Source.ScreenShare, chosen);
    expect(bitrate()).toBe(4_000_000);
  });

  it('holds only a live share to the overload ceiling, at the chosen bitrate', () => {
    const config = useVoiceStore.getState().screenShareConfig;
    useVoiceStore.setState({ screenShareFpsCap: 30 });
    const live = buildScreenShareOptions(config, fakeRoom());
    expect(live.capture.frameRate).toBe(30);
    expect(live.overdrive).toMatchObject({ maxFramerate: 30, maxBitrate: 18_000_000 });
    expect(buildScreenShareOptions(config).capture.frameRate).toBe(60);
    expect(useVoiceStore.getState().screenShareConfig.fps).toBe(60);
  });

  it('judges a two-layer encoder by its full layer', () => {
    expect(isSoftwareH264('OpenH264')).toBe(true);
    expect(isSoftwareH264('SimulcastEncoderAdapter (OpenH264, MediaFoundationVideoEncodeAccelerator)')).toBe(false);
    expect(isSoftwareH264('SimulcastEncoderAdapter (OpenH264, OpenH264)')).toBe(true);
    expect(isSoftwareH264(null)).toBe(false);
  });

  it('publishes VP9 directly without enabling the H.264 SDP hook', async () => {
    const room = fakeRoom();
    const video = makeVideoTrack();
    attachPublishedSender(room, video, [
      ['codec-vp9', { id: 'codec-vp9', type: 'codec', mimeType: 'video/VP9' }],
      ['outbound-vp9', {
        id: 'outbound-vp9', type: 'outbound-rtp', kind: 'video', codecId: 'codec-vp9', bytesSent: 100,
      }],
    ]);

    await publishScreenShare(room, makeStream(video));
    await vi.advanceTimersByTimeAsync(0);

    expect(room.localParticipant.publishTrack).toHaveBeenCalledWith(
      expect.anything(),
      expect.objectContaining({ source: Track.Source.ScreenShare, videoCodec: 'vp9' }),
    );
    expect(getPublishedScreenShareCodec()).toBe('vp9');
    expect(sdp.activate).not.toHaveBeenCalled();
    expect(sdp.deactivate).not.toHaveBeenCalled();
  });

  it('uses the persisted codec on the first publication and keeps it after stop', async () => {
    const room = fakeRoom();
    const video = makeVideoTrack();
    attachPublishedSender(room, video, [
      ['codec-h264', { id: 'codec-h264', type: 'codec', mimeType: 'video/H264' }],
      ['outbound-h264', {
        id: 'outbound-h264', type: 'outbound-rtp', kind: 'video', codecId: 'codec-h264',
        bytesSent: 100, encoderImplementation: 'VideoToolbox',
      }],
    ]);
    useVoiceStore.getState().setScreenShareConfig({ codec: 'h264' });

    await publishScreenShare(room, makeStream(video));
    await vi.advanceTimersByTimeAsync(0);
    expect(room.localParticipant.publishTrack).toHaveBeenCalledWith(
      expect.anything(),
      expect.objectContaining({ videoCodec: 'h264' }),
    );
    expect(getPublishedScreenShareCodec()).toBe('h264');
    expect(sdp.activate).toHaveBeenCalledOnce();
    expect(sdp.deactivate).toHaveBeenCalledOnce();

    await stopScreenShare(room);
    expect(getPublishedScreenShareCodec()).toBeNull();
    expect(useVoiceStore.getState().screenShareConfig.codec).toBe('h264');
    const persisted = JSON.parse(localStorage.getItem('backspace-voice-settings') ?? '{}');
    expect(persisted.state.screenShareConfig.codec).toBe('h264');
  });

  it('requests unprocessed stereo capture and publishes stereo music audio', async () => {
    const video = makeTrack('video');
    const audio = makeTrack('audio');
    const stream = makeStream(video, audio);
    const getDisplayMedia = vi.fn().mockResolvedValue(stream);
    Object.defineProperty(navigator, 'mediaDevices', {
      configurable: true,
      value: { getDisplayMedia },
    });

    await stageScreenCapture();
    expect(getDisplayMedia).toHaveBeenCalledWith(expect.objectContaining({
      audio: expect.objectContaining({
        channelCount: 2,
        echoCancellation: false,
        noiseSuppression: false,
        autoGainControl: false,
        restrictOwnAudio: true,
      }),
    }));

    const room = fakeRoom();
    await publishScreenShare(room, stream);
    expect(room.localParticipant.publishTrack).toHaveBeenCalledWith(
      audio,
      expect.objectContaining({
        source: Track.Source.ScreenShareAudio,
        audioPreset: AudioPresets.musicHighQualityStereo,
        dtx: false,
        red: false,
        forceStereo: true,
      }),
    );
  });

  it('keeps the measured Gaming/Text adaptation and dynacast-managed VP8 backup without the ignored minBitrate member', () => {
    const base = useVoiceStore.getState().screenShareConfig;
    const gaming = buildScreenShareOptions({ ...base, mode: 'gaming' });
    const text = buildScreenShareOptions({ ...base, mode: 'text' });

    expect(gaming.contentHint).toBe('motion');
    expect(gaming.overdrive.degradationPreference).toBe('balanced');
    expect(text.contentHint).toBe('detail');
    expect(text.overdrive.degradationPreference).toBe('maintain-resolution');
    expect(gaming.publish.backupCodecPolicy).toBe(BackupCodecPolicy.SIMULCAST);
    expect(gaming.overdrive).not.toHaveProperty('minBitrate');
  });

  it('retries until the screen-share sender is ready and reasserts the ceiling at five seconds', async () => {
    const video = makeVideoTrack();
    const publicationTrack = { mediaStreamTrack: video };
    const publication = { source: Track.Source.ScreenShare, track: publicationTrack };
    const room = fakeRoom();
    room.localParticipant.getTrackPublications.mockReturnValue([publication]);

    const sender = {
      track: { id: video.id },
      getParameters: vi.fn(() => ({ encodings: [{ active: true }] })),
      setParameters: vi.fn().mockResolvedValue(undefined),
    };
    const peerConnection = { getSenders: vi.fn((): typeof sender[] => []) };
    internals.getPublisherPC.mockReturnValue(peerConnection);
    internals.getMediaStreamTrack.mockImplementation((track) => track.mediaStreamTrack);

    await publishScreenShare(room, makeStream(video));
    await vi.advanceTimersByTimeAsync(0);
    expect(sender.setParameters).not.toHaveBeenCalled();

    peerConnection.getSenders.mockReturnValue([sender]);
    await vi.advanceTimersByTimeAsync(250);
    expect(sender.setParameters).toHaveBeenCalledOnce();
    expect(video.applyConstraints).toHaveBeenCalledOnce();
    expect(sender.setParameters).toHaveBeenLastCalledWith(expect.objectContaining({
      encodings: [expect.objectContaining({ maxBitrate: 18_000_000, maxFramerate: 60 })],
      degradationPreference: 'balanced',
    }));

    await vi.advanceTimersByTimeAsync(4750);
    expect(sender.setParameters).toHaveBeenCalledTimes(2);
    expect(video.applyConstraints).toHaveBeenCalledOnce();
  });

  it('retries an empty placeholder encoding and continues when capture constraints fail', async () => {
    const video = makeVideoTrack();
    video.applyConstraints.mockRejectedValue(new DOMException('unsupported', 'OverconstrainedError'));
    const publicationTrack = { mediaStreamTrack: video };
    const publication = { source: Track.Source.ScreenShare, track: publicationTrack };
    const room = fakeRoom();
    room.localParticipant.getTrackPublications.mockReturnValue([publication]);
    let encodings: RTCRtpEncodingParameters[] = [{}];
    const sender = {
      track: { id: video.id },
      getParameters: vi.fn(() => ({ encodings })),
      setParameters: vi.fn().mockResolvedValue(undefined),
      getStats: vi.fn().mockResolvedValue(new Map()),
    };
    internals.getPublisherPC.mockReturnValue({ getSenders: vi.fn(() => [sender]) });
    internals.getMediaStreamTrack.mockImplementation((track) => track.mediaStreamTrack);
    vi.spyOn(console, 'warn').mockImplementation(() => {});

    await publishScreenShare(room, makeStream(video));
    await vi.advanceTimersByTimeAsync(0);
    expect(sender.setParameters).not.toHaveBeenCalled();

    encodings = [{ active: true }];
    await vi.advanceTimersByTimeAsync(250);
    expect(sender.setParameters).toHaveBeenCalledOnce();
    await vi.advanceTimersByTimeAsync(4750);
    expect(sender.setParameters).toHaveBeenCalledTimes(2);
    expect(video.applyConstraints).toHaveBeenCalledOnce();
  });

  it('retries negotiated-codec inspection until the sender appears', async () => {
    const video = makeVideoTrack();
    const publicationTrack = { mediaStreamTrack: video };
    const publication = { source: Track.Source.ScreenShare, track: publicationTrack };
    const room = fakeRoom();
    room.localParticipant.getTrackPublications.mockReturnValue([publication]);
    const sender = {
      track: { id: video.id },
      getParameters: vi.fn(() => ({ encodings: [{ active: true }] })),
      setParameters: vi.fn().mockResolvedValue(undefined),
      getStats: vi.fn().mockResolvedValue(new Map([
        ['codec-vp9', { id: 'codec-vp9', type: 'codec', mimeType: 'video/VP9' }],
        ['outbound-vp9', {
          id: 'outbound-vp9', type: 'outbound-rtp', kind: 'video', codecId: 'codec-vp9', bytesSent: 100,
        }],
      ])),
    };
    const peerConnection = { getSenders: vi.fn((): typeof sender[] => []) };
    internals.getPublisherPC.mockReturnValue(peerConnection);
    internals.getMediaStreamTrack.mockImplementation((track) => track.mediaStreamTrack);

    await publishScreenShare(room, makeStream(video));
    await vi.advanceTimersByTimeAsync(0);
    expect(getPublishedScreenShareCodec()).toBeNull();

    peerConnection.getSenders.mockReturnValue([sender]);
    await vi.advanceTimersByTimeAsync(1000);
    expect(getPublishedScreenShareCodec()).toBe('vp9');
  });

  it('warns with localized copy when H264 falls back to OpenH264 software encoding', async () => {
    useVoiceStore.getState().setScreenShareConfig({ codec: 'h264' });
    const video = makeVideoTrack();
    const room = fakeRoom();
    attachPublishedSender(room, video, [
      ['codec-h264', { id: 'codec-h264', type: 'codec', mimeType: 'video/H264' }],
      ['codec-vp8', { id: 'codec-vp8', type: 'codec', mimeType: 'video/VP8' }],
      ['outbound-h264', {
        id: 'outbound-h264', type: 'outbound-rtp', kind: 'video', codecId: 'codec-h264',
        bytesSent: 100, encoderImplementation: 'OpenH264',
      }],
      ['outbound-vp8', {
        id: 'outbound-vp8', type: 'outbound-rtp', kind: 'video', codecId: 'codec-vp8',
        bytesSent: 0, encoderImplementation: 'libvpx',
      }],
    ]);
    const addToast = vi.spyOn(useUIStore.getState(), 'addToast');

    await publishScreenShare(room, makeStream(video));
    await vi.advanceTimersByTimeAsync(0);

    expect(getPublishedScreenShareCodec()).toBe('h264');
    expect(addToast).toHaveBeenCalledWith(
      i18n.t('voice:streamSettings.softwareH264Fallback'),
      'warning',
      8000,
    );
  });

  it('migrates older saved settings to VP9 once and persists subsequent choices', async () => {
    localStorage.setItem('backspace-voice-settings', JSON.stringify({
      version: 13,
      state: {
        screenShareConfig: {
          height: 1080,
          fps: 30,
          mode: 'text',
          customBitrateKbps: null,
          shareAudio: false,
        },
      },
    }));

    await useVoiceStore.persist.rehydrate();
    expect(useVoiceStore.getState().screenShareConfig.codec).toBe('vp9');

    useVoiceStore.getState().setScreenShareConfig({ codec: 'h264' });
    await useVoiceStore.persist.rehydrate();
    expect(useVoiceStore.getState().screenShareConfig.codec).toBe('h264');
  });
});
