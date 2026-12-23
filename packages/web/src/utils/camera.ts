import { Track, type LocalVideoTrack, type Room, type VideoCaptureOptions } from 'livekit-client';
import type { InstanceStreamingLimits } from '@veyvox/shared';
import { WIDTH_MAP, type StandardResolution } from '@veyvox/shared/src/constants';
import { getStreamingLimits, resolveCameraLimits } from '../stores/settingsStore';
import { useVoiceStore, type CameraConfig } from '../stores/voiceStore';
import { resolveCameraSource, usesCameraFacing, withCameraRetry } from './cameraSource';
import { applyOverdrive, type OverdriveOptions } from './screenShare';
import { consumeIntentionalCameraOff, markIntentionalCameraOff } from './voiceActions';

export interface CameraBuildResult {
  capture: { width: number; height: number; frameRate: number };
  publish: {
    videoCodec: 'h264' | 'vp8';
    videoEncoding: { maxBitrate: number; maxFramerate: number };
    simulcast: true;
  };
  overdrive: OverdriveOptions;
}

export { resolveCameraLimits };

/**
 * H.264 everywhere but on Android, whose WebView and Chrome have no software
 * encoder for it: the camera would depend on the phone's own encoder accepting
 * every simulcast size, and an Android 10 WebView has none to offer at all.
 * VP8 is encoded in software and every client decodes it.
 */
export function resolveCameraCodec(): 'h264' | 'vp8' {
  if (typeof navigator !== 'undefined' && navigator.userAgent.includes('Android')) return 'vp8';
  if (typeof RTCRtpSender === 'undefined') return 'h264';
  const codecs = RTCRtpSender.getCapabilities?.('video')?.codecs;
  return !codecs || codecs.some(({ mimeType }) => mimeType.toLowerCase() === 'video/h264') ? 'h264' : 'vp8';
}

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
  const width = WIDTH_MAP[config.height as StandardResolution] ?? 1280;
  const bitrateBps = (config.customBitrateKbps ?? camera.defaultBitrateKbps) * 1000;

  return {
    capture: { width, height: config.height, frameRate: config.fps },
    publish: {
      videoCodec: resolveCameraCodec(),
      videoEncoding: { maxBitrate: bitrateBps, maxFramerate: config.fps },
      simulcast: true,
    },
    overdrive: {
      maxBitrate: bitrateBps,
      maxFramerate: config.fps,
      degradationPreference: 'maintain-framerate',
    },
  };
}

/** The capture a phone falls back to when the wanted one does not open. */
const MODEST_CAPTURE = { width: 640, height: 480, frameRate: 30 };

async function cameraCapture(options: CameraBuildResult, modest: boolean): Promise<VideoCaptureOptions> {
  const source = await resolveCameraSource();
  const resolution = modest ? MODEST_CAPTURE : options.capture;
  return {
    resolution,
    frameRate: resolution.frameRate,
    ...(modest ? { facingMode: source.facingMode } : source),
  };
}

/** Open the chosen camera and publish it. Rejects with the camera's own error. */
export async function publishCamera(room: Room, options: CameraBuildResult = buildCameraOptions()): Promise<void> {
  // A phone starts from a new publication. LiveKit would otherwise unmute the
  // previous one, which opens the lens and keeps the codec it had back then.
  const previous = room.localParticipant.getTrackPublication(Track.Source.Camera)?.track;
  if (usesCameraFacing() && previous) await room.localParticipant.unpublishTrack(previous);
  // Left over from the last camera-off, it would hide the end of this capture.
  consumeIntentionalCameraOff();
  await withCameraRetry(async (modest) => {
    await room.localParticipant.setCameraEnabled(true, await cameraCapture(options, modest), options.publish);
  });
}

/**
 * Move a live camera to the chosen side in place, so the others keep the same
 * track. LiveKit closes the open lens first: phones rarely open two at once.
 */
export async function restartCamera(room: Room): Promise<void> {
  const track = room.localParticipant.getTrackPublication(Track.Source.Camera)?.track as LocalVideoTrack | undefined;
  if (!track) return;
  const options = buildCameraOptions();
  await withCameraRetry(async (modest) => track.restartTrack(await cameraCapture(options, modest)));
}

async function republishCamera(room: Room, options: CameraBuildResult): Promise<void> {
  markIntentionalCameraOff();
  await room.localParticipant.setCameraEnabled(false);
  // The user may have turned the camera off while the new constraints were
  // being negotiated: re-enabling here would light it back up behind their
  // back. The quality effect only runs while isCameraOn, so a stale call is
  // simply dropped.
  if (!useVoiceStore.getState().isCameraOn) return;
  await publishCamera(room, options);
}

let cameraQualityGeneration = 0;
let cameraQualityQueue: Promise<void> = Promise.resolve();

async function applyCameraQuality(room: Room): Promise<void> {
  const generation = ++cameraQualityGeneration;
  const options = buildCameraOptions(getStreamingLimits());

  const publication = room.localParticipant
    .getTrackPublications()
    .find((p) => p.source === Track.Source.Camera);
  const mediaTrack = publication?.track?.mediaStreamTrack;
  if (!publication?.track || !mediaTrack) return;

  try {
    await mediaTrack.applyConstraints({
      width: { ideal: options.capture.width },
      height: { ideal: options.capture.height },
      frameRate: { ideal: options.capture.frameRate },
    });
  } catch (err) {
    console.warn('[Camera] applyConstraints failed; republishing the camera', err);
    if (generation === cameraQualityGeneration) await republishCamera(room, options);
    return;
  }

  if (generation !== cameraQualityGeneration) return;
  await applyOverdrive(room, Track.Source.Camera, options.overdrive);

  window.setTimeout(() => {
    if (generation !== cameraQualityGeneration) return;
    void applyOverdrive(room, Track.Source.Camera, options.overdrive);
  }, 5000);
}

/**
 * Apply the effective camera quality to a live publication. Calls are queued
 * so rapid control changes cannot interleave their constraints and sender
 * parameters; the newest call owns the 5 s re-assert.
 */
export function requestCameraQuality(room: Room): Promise<void> {
  const run = cameraQualityQueue.then(() => applyCameraQuality(room));
  cameraQualityQueue = run.catch(() => {});
  return run;
}
