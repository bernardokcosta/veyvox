import type { InstanceStreamingLimits } from '@veyvox/shared';
import { WIDTH_MAP, type StandardResolution } from '@veyvox/shared/src/constants';
import { getStreamingLimits, resolveCameraLimits } from '../stores/settingsStore';
import { useVoiceStore, type CameraConfig } from '../stores/voiceStore';
import type { CallMedia, Outgoing } from '../voice/callMedia';
import { cameraEncodings, type PictureQuality } from '../voice/encodings';
import { resolveCameraSource, usesCameraFacing, withCameraRetry } from './cameraSource';

export interface CameraBuildResult {
  capture: { width: number; height: number; frameRate: number };
  quality: PictureQuality;
}

export { resolveCameraLimits };

function nearest(values: readonly number[], target: number): number {
  return values.reduce((a, b) => (Math.abs(b - target) < Math.abs(a - target) ? b : a));
}

/**
 * The saved choice fitted to the instance's limits, without writing it back.
 * In `fixed` mode the admin's default is the whole policy and the saved choice
 * is ignored.
 */
export function effectiveCameraConfig(
  saved: CameraConfig,
  limits: InstanceStreamingLimits | null | undefined,
): CameraConfig {
  const camera = resolveCameraLimits(limits);
  if (camera.mode === 'fixed') {
    return {
      height: camera.defaultResolution,
      fps: camera.defaultFramerate,
      customBitrateKbps: null,
    };
  }

  let { height, fps, customBitrateKbps } = saved;
  if (camera.allowedResolutions.length > 0 && !camera.allowedResolutions.includes(height)) {
    height = nearest(camera.allowedResolutions, height);
  }
  if (camera.allowedFramerates.length > 0 && !camera.allowedFramerates.includes(fps)) {
    fps = nearest(camera.allowedFramerates, fps);
  }
  if (customBitrateKbps != null) {
    customBitrateKbps = camera.allowCustomBitrate
      ? Math.min(Math.max(customBitrateKbps, camera.minBitrateKbps), camera.maxBitrateKbps)
      : null;
  }
  return { height, fps, customBitrateKbps };
}

export function buildCameraOptions(
  limits: InstanceStreamingLimits = getStreamingLimits(),
  saved: CameraConfig = useVoiceStore.getState().cameraConfig,
): CameraBuildResult {
  const camera = resolveCameraLimits(limits);
  const config = effectiveCameraConfig(saved, limits);
  return {
    capture: {
      width: WIDTH_MAP[config.height as StandardResolution] ?? 1280,
      height: config.height,
      frameRate: config.fps,
    },
    quality: {
      maxBitrate: (config.customBitrateKbps ?? camera.defaultBitrateKbps) * 1000,
      maxFramerate: config.fps,
    },
  };
}

/** The capture a phone falls back to when the wanted one does not open. */
const MODEST_CAPTURE = { width: 640, height: 480, frameRate: 30 };
/** A face is there at once, instead of after the estimate has grown from nothing. */
const START_KBPS = 1000;

function captureSize({ width, height, frameRate }: CameraBuildResult['capture']): MediaTrackConstraints {
  return { width: { ideal: width }, height: { ideal: height }, frameRate: { ideal: frameRate } };
}

/** What each live camera was asked for. Asking again for the same only makes it blink, or worse. */
const askedFor = new WeakMap<MediaStreamTrack, string>();

async function openCamera(modest: boolean): Promise<MediaStreamTrack> {
  const { deviceId, facingMode } = await resolveCameraSource();
  const stream = await navigator.mediaDevices.getUserMedia({
    video: {
      ...captureSize(modest ? MODEST_CAPTURE : buildCameraOptions().capture),
      ...(facingMode && { facingMode }),
      ...(deviceId && !modest && { deviceId: typeof deviceId === 'string' ? { exact: deviceId } : deviceId }),
    },
  });
  const track = stream.getVideoTracks()[0];
  if (!track) {
    throw new DOMException('The capture has no picture', 'NotFoundError');
  }
  track.contentHint = 'motion';
  if (!modest) {
    askedFor.set(track, JSON.stringify(buildCameraOptions().capture));
  }
  return track;
}

/** Movement matters more than detail in a face: fewer pixels rather than fewer frames. */
const DEGRADATION: RTCDegradationPreference = 'maintain-framerate';

function cameraOutgoing(track: MediaStreamTrack): Outgoing {
  return {
    track,
    ...cameraEncodings(track.getSettings(), buildCameraOptions().quality),
    codec: 'vp8',
    codecOptions: { videoGoogleStartBitrate: START_KBPS },
    degradationPreference: DEGRADATION,
  };
}

/** How many sizes the live camera is sent in: the one thing that is settled when it starts. */
let sentSizes = 0;

async function send(media: CallMedia, track: MediaStreamTrack): Promise<void> {
  const outgoing = cameraOutgoing(track);
  sentSizes = outgoing.sizes.length;
  await media.publish('camera', outgoing);
}

/** Open the chosen camera and send it. Rejects with the camera's own error. */
export async function publishCamera(media: CallMedia): Promise<MediaStreamTrack> {
  const track = await withCameraRetry(openCamera);
  try {
    await send(media, track);
  } catch (error) {
    track.stop();
    throw error;
  }
  return track;
}

/**
 * Move a live camera to the chosen device or side, so the others keep the same
 * picture. Phones and some webcams do not open a second lens while one is open:
 * then the open one is closed first. Rejects when the chosen one does not open;
 * the track that is sent may have ended by then.
 */
export async function switchCamera(media: CallMedia): Promise<MediaStreamTrack> {
  const before = media.sending('camera');
  let track: MediaStreamTrack;
  if (usesCameraFacing()) {
    before?.stop();
    track = await withCameraRetry(openCamera);
  } else {
    try {
      track = await openCamera(false);
    } catch (error) {
      console.warn('[Camera] Could not open the other camera beside this one; closing this one first', error);
      before?.stop();
      track = await openCamera(false);
    }
  }
  if (media.sending('camera') !== before) {
    // Turned off meanwhile.
    track.stop();
    return track;
  }
  if (cameraOutgoing(track).sizes.length === sentSizes) {
    await media.replaceTrack('camera', track);
    await media.setQuality('camera', cameraOutgoing(track));
  } else {
    await send(media, track);
  }
  return track;
}

let cameraQualityQueue: Promise<void> = Promise.resolve();

async function applyCameraQuality(media: CallMedia): Promise<void> {
  const track = media.sending('camera');
  if (!track) {
    return;
  }
  const { capture } = buildCameraOptions();
  if (askedFor.get(track) !== JSON.stringify(capture)) {
    askedFor.set(track, JSON.stringify(capture));
    try {
      await track.applyConstraints(captureSize(capture));
    } catch (err) {
      // It stays at the size it has, with the new bitrate.
      console.warn('[Camera] The camera did not take the new size:', err);
    }
  }
  if (media.sending('camera') !== track) {
    return;
  }
  const outgoing = cameraOutgoing(track);
  if (outgoing.sizes.length === sentSizes) {
    await media.setQuality('camera', outgoing);
  } else {
    await send(media, track);
  }
}

/**
 * Apply the effective camera quality to a live camera. Calls are queued so that
 * quick changes of a control cannot mix their constraints and encoder settings.
 */
export function requestCameraQuality(media: CallMedia): Promise<void> {
  const run = cameraQualityQueue.then(() => applyCameraQuality(media));
  cameraQualityQueue = run.catch(() => {});
  return run;
}
