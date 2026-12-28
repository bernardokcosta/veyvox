import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { CameraStreamingLimits, InstanceStreamingLimits } from '@veyvox/shared';

vi.mock('../audio/AudioManager', () => ({
  AudioManager: {
    getInstance: vi.fn().mockReturnValue({
      setOutputDevice: vi.fn(),
      setVolume: vi.fn(),
    }),
  },
}));

import { useSettingsStore } from '../stores/settingsStore';
import { useVoiceStore } from '../stores/voiceStore';
import { FakeCall, fakeStream, fakeTrack } from '../voice/testing';
import {
  buildCameraOptions, effectiveCameraConfig, publishCamera, requestCameraQuality, resolveCameraLimits, switchCamera,
  type CameraBuildResult,
} from './camera';

function limitsWith(camera: Partial<CameraStreamingLimits>): InstanceStreamingLimits {
  return {
    maxBitrateKbps: 20000,
    minBitrateKbps: 500,
    bitrateStepKbps: 500,
    allowedResolutions: [540, 720, 1080],
    allowedFramerates: [30, 45, 60],
    maxResolution: 1080,
    maxFramerate: 60,
    discoveryEnabled: true,
    directoryEnabled: false,
    directoryConfigured: false,
    bitrateMatrixOverrides: null,
    allowCustomBitrate: true,
    camera: {
      mode: 'user-choice',
      defaultResolution: 720,
      defaultFramerate: 30,
      defaultBitrateKbps: 2000,
      allowedResolutions: [540, 720, 1080],
      allowedFramerates: [30, 60],
      minBitrateKbps: 300,
      maxBitrateKbps: 4000,
      allowCustomBitrate: true,
      ...camera,
    },
  };
}

describe('resolveCameraLimits', () => {
  it('falls back to the fixed default when an older host omits the field', () => {
    const legacy: InstanceStreamingLimits = { ...limitsWith({}) };
    delete legacy.camera;
    expect(resolveCameraLimits(legacy).mode).toBe('fixed');
  });
});

describe('effectiveCameraConfig', () => {
  it('ignores the saved choice in fixed mode', () => {
    const config = effectiveCameraConfig(
      { height: 1080, fps: 60, customBitrateKbps: 3500 },
      limitsWith({ mode: 'fixed', defaultResolution: 540, defaultFramerate: 30 }),
    );
    expect(config).toEqual({ height: 540, fps: 30, customBitrateKbps: null });
  });

  it('snaps resolution and frame rate to the allowed values', () => {
    const config = effectiveCameraConfig(
      { height: 900, fps: 45, customBitrateKbps: null },
      limitsWith({ allowedResolutions: [540, 720], allowedFramerates: [30, 60] }),
    );
    expect(config.height).toBe(720);
    expect(config.fps).toBe(30);
  });

  it('clamps a custom bitrate and drops it when the host forbids custom', () => {
    const clamped = effectiveCameraConfig(
      { height: 720, fps: 30, customBitrateKbps: 9000 },
      limitsWith({ maxBitrateKbps: 4000 }),
    );
    expect(clamped.customBitrateKbps).toBe(4000);

    const dropped = effectiveCameraConfig(
      { height: 720, fps: 30, customBitrateKbps: 9000 },
      limitsWith({ allowCustomBitrate: false }),
    );
    expect(dropped.customBitrateKbps).toBeNull();
  });
});

describe('buildCameraOptions', () => {
  it('converts kbps to bps and derives the 16:9 width', () => {
    const options: CameraBuildResult = buildCameraOptions(
      limitsWith({ defaultBitrateKbps: 2500 }),
      { height: 1080, fps: 60, customBitrateKbps: null },
    );
    expect(options.capture).toEqual({ width: 1920, height: 1080, frameRate: 60 });
    expect(options.quality).toEqual({ maxBitrate: 2_500_000, maxFramerate: 60 });
  });

  it('uses a custom bitrate when the host allows it', () => {
    const options = buildCameraOptions(
      limitsWith({}),
      { height: 720, fps: 30, customBitrateKbps: 1200 },
    );
    expect(options.quality.maxBitrate).toBe(1_200_000);
  });
});

describe('the camera in a call', () => {
  const HD = { width: 1280, height: 720 };
  const getUserMedia = vi.fn<(constraints: MediaStreamConstraints) => Promise<MediaStream>>();
  let call: FakeCall;

  function use(userAgent: string, extra = {}): void {
    vi.stubGlobal('navigator', { userAgent, mediaDevices: { getUserMedia, enumerateDevices: async () => [] }, ...extra });
  }

  beforeEach(async () => {
    vi.spyOn(console, 'warn').mockImplementation(() => {});
    getUserMedia.mockReset().mockImplementation(async () => fakeStream(fakeTrack('video', HD)));
    use('Mozilla/5.0 (Windows NT 10.0)');
    useSettingsStore.setState({ streamingLimits: limitsWith({}) });
    useVoiceStore.setState({ cameraConfig: { height: 720, fps: 30, customBitrateKbps: null }, cameraDeviceId: null });
    call = new FakeCall();
    call.ready();
    await vi.waitFor(() => expect(call.media.state).toBe('connected'));
  });

  afterEach(() => {
    call.media.close();
    vi.unstubAllGlobals();
  });

  it('goes out in three sizes, the full one at the chosen quality', async () => {
    await publishCamera(call.media);

    expect(getUserMedia.mock.calls[0]![0]).toMatchObject({ video: { width: { ideal: 1280 }, height: { ideal: 720 }, frameRate: { ideal: 30 } } });
    expect(call.asked('publish')).toMatchObject([{ source: 'camera', sizes: [320, 640, 1280] }]);
    expect(call.send.producers[0]!.rtpSender.parameters.encodings.at(-1)).toMatchObject({ maxBitrate: 2_000_000, maxFramerate: 30 });
  });

  it('settles for less on a phone whose camera does not open as asked', async () => {
    use('Mozilla/5.0 (Linux; Android 17)', { platform: 'Linux', maxTouchPoints: 5 });
    getUserMedia.mockRejectedValueOnce(Object.assign(new Error('busy'), { name: 'NotReadableError' }));
    await publishCamera(call.media);

    expect(getUserMedia.mock.calls.map(([{ video }]) => video)).toMatchObject([
      { facingMode: 'user', width: { ideal: 1280 } }, { width: { ideal: 640 } },
    ]);
  });

  it('closes the camera again when the server refuses the picture', async () => {
    const track = fakeTrack('video', HD);
    getUserMedia.mockResolvedValue(fakeStream(track));
    call.reply = () => ({ error: 'not allowed' });

    await expect(publishCamera(call.media)).rejects.toThrow();
    expect(track.readyState).toBe('ended');
  });

  it('takes a new quality without going out again, and asks the camera only for what is new', async () => {
    const track = await publishCamera(call.media);
    const applyConstraints = vi.spyOn(track, 'applyConstraints');
    await requestCameraQuality(call.media);
    expect(applyConstraints).not.toHaveBeenCalled();

    useVoiceStore.setState({ cameraConfig: { height: 540, fps: 30, customBitrateKbps: 800 } });
    await requestCameraQuality(call.media);
    expect(applyConstraints).toHaveBeenCalledExactlyOnceWith({
      width: { ideal: 960 }, height: { ideal: 540 }, frameRate: { ideal: 30 },
    });
    expect(call.send.producers[0]!.rtpSender.parameters.encodings.at(-1)).toMatchObject({ maxBitrate: 800_000 });
    expect(call.asked('publish')).toHaveLength(1);
  });

  it('moves to another device without the others losing the picture', async () => {
    const before = await publishCamera(call.media);
    const after = await switchCamera(call.media);

    expect(call.asked('publish')).toHaveLength(1);
    expect(call.send.producers[0]!.track).toBe(after);
    expect([before.readyState, after.readyState]).toEqual(['ended', 'live']);
  });

  it('closes the open device first when two do not go together', async () => {
    const before = await publishCamera(call.media);
    getUserMedia.mockImplementationOnce(async () => {
      expect(before.readyState).toBe('live');
      throw new DOMException('busy', 'NotReadableError');
    });
    expect((await switchCamera(call.media)).readyState).toBe('live');
    expect(before.readyState).toBe('ended');
  });

  it('stays off when it was turned off while the other device opened', async () => {
    await publishCamera(call.media);
    getUserMedia.mockImplementationOnce(async () => {
      await call.media.unpublish('camera');
      return fakeStream(fakeTrack('video', HD));
    });
    expect((await switchCamera(call.media)).readyState).toBe('ended');
    expect(call.media.sending('camera')).toBeNull();
  });
});
