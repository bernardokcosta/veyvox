import type { VideoCaptureOptions } from 'livekit-client';
import { useVoiceStore } from '../stores/voiceStore';
import { mediaErrorName } from './mediaErrors';

/** `user` is the front camera of a phone, `environment` the rear one. */
export type CameraFacing = 'user' | 'environment';

/**
 * Phones and tablets pick a camera by the side it is on. Their device list
 * names every lens apart ("camera 2, facing back"), and its ids do not survive
 * a reinstall, so the saved device id is a desktop preference only.
 */
export function usesCameraFacing(): boolean {
  if (typeof navigator === 'undefined') return false;
  return /Android|iPhone|iPad|iPod/.test(navigator.userAgent)
    // iPadOS presents itself as a Mac.
    || (navigator.platform === 'MacIntel' && navigator.maxTouchPoints > 1);
}

/** The front camera shows its owner as a mirror does. The rear one must not. */
export function isCameraMirrored(facing: CameraFacing): boolean {
  return !usesCameraFacing() || facing === 'user';
}

/**
 * Android numbers its lenses with the main one of each side first, while
 * `facingMode` alone may open the ultra-wide or the telephoto. Null without a
 * camera grant (no labels yet) and wherever lenses are named another way.
 */
async function findMainLens(facing: CameraFacing): Promise<string | null> {
  const side = facing === 'user' ? 'front' : 'back';
  try {
    const lenses = (await navigator.mediaDevices.enumerateDevices()).flatMap(({ kind, deviceId, label }) => {
      const match = kind === 'videoinput' ? /camera2? (\d+), facing (front|back)/i.exec(label) : null;
      return match && match[2]?.toLowerCase() === side ? [{ deviceId, index: Number(match[1]) }] : [];
    });
    return lenses.sort((a, b) => a.index - b.index)[0]?.deviceId || null;
  } catch {
    return null;
  }
}

/** The camera the user chose, as capture constraints. */
export async function resolveCameraSource(): Promise<Pick<VideoCaptureOptions, 'deviceId' | 'facingMode'>> {
  const { cameraDeviceId, cameraFacing } = useVoiceStore.getState();
  if (!usesCameraFacing()) return cameraDeviceId ? { deviceId: cameraDeviceId } : {};
  const lens = await findMainLens(cameraFacing);
  return { facingMode: cameraFacing, ...(lens ? { deviceId: { ideal: lens } } : {}) };
}

const REOPEN_DELAY_MS = 400;
const REFUSED = ['NotAllowedError', 'SecurityError', 'NotFoundError'];

/**
 * Open a phone's camera, once more if the first try fails. Android gives a
 * camera back a moment after the previous capture stopped, and some phones
 * reject a size they claim to support: the second try waits and is told to
 * settle for less. A refusal or a missing camera is final.
 */
export async function withCameraRetry<T>(open: (modest: boolean) => Promise<T>): Promise<T> {
  try {
    return await open(false);
  } catch (error) {
    if (!usesCameraFacing() || REFUSED.includes(mediaErrorName(error))) throw error;
    console.warn('[Camera] Could not open the camera; trying once more', error);
    await new Promise((resolve) => setTimeout(resolve, REOPEN_DELAY_MS));
    return open(true);
  }
}

/** The chosen camera for a preview. The caller owns the stream and stops it. */
export async function openCameraPreview(): Promise<MediaStream> {
  const { deviceId, facingMode } = await resolveCameraSource();
  if (!facingMode) {
    return navigator.mediaDevices.getUserMedia({
      video: typeof deviceId === 'string' ? { deviceId: { exact: deviceId } } : true,
    });
  }
  return withCameraRetry((modest) => navigator.mediaDevices.getUserMedia({
    video: modest
      ? { facingMode: { ideal: facingMode } }
      : { facingMode: { ideal: facingMode }, deviceId, width: { ideal: 1280 }, height: { ideal: 720 } },
  }));
}

export type CameraProblem = 'denied' | 'inUse' | 'unavailable' | 'notFound' | 'failed';

export function describeCameraProblem(error: unknown): CameraProblem {
  switch (mediaErrorName(error)) {
    case 'NotAllowedError':
    case 'SecurityError': return 'denied';
    case 'NotReadableError':
    case 'TrackStartError': return 'inUse';
    case 'OverconstrainedError': return 'unavailable';
    case 'NotFoundError': return 'notFound';
    default: return 'failed';
  }
}
