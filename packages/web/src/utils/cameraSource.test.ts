import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

vi.mock('../audio/AudioManager', () => ({ AudioManager: { getInstance: () => ({}) } }));

import { useVoiceStore } from '../stores/voiceStore';
import { describeCameraProblem, isCameraMirrored, openCameraPreview, resolveCameraSource, withCameraRetry } from './cameraSource';

const lens = (deviceId: string, label: string) => ({ kind: 'videoinput', deviceId, label });
const LENSES = [
  lens('tele', 'camera 3, facing back'), lens('main', 'camera 0, facing back'),
  lens('selfie', 'camera 1, facing front'), lens('wide', 'camera 2, facing back'),
];
let getUserMedia: ReturnType<typeof vi.fn>;

function device(userAgent: string, devices: unknown[] = LENSES): void {
  getUserMedia = vi.fn(async () => 'stream');
  vi.stubGlobal('navigator', {
    userAgent, platform: 'Linux', maxTouchPoints: 0,
    mediaDevices: { getUserMedia, enumerateDevices: async () => devices },
  });
}
const failure = (name: string) => Object.assign(new Error(name), { name });

beforeEach(() => {
  vi.useFakeTimers();
  vi.spyOn(console, 'warn').mockImplementation(() => {});
  useVoiceStore.setState({ cameraFacing: 'user', cameraDeviceId: null });
});
afterEach(() => {
  vi.useRealTimers();
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});

describe('the camera of a phone', () => {
  it('is the main lens of the chosen side', async () => {
    device('Android 17');
    expect(await resolveCameraSource()).toEqual({ facingMode: 'user', deviceId: { ideal: 'selfie' } });
    useVoiceStore.setState({ cameraFacing: 'environment' });
    expect(await resolveCameraSource()).toEqual({ facingMode: 'environment', deviceId: { ideal: 'main' } });
  });

  it('is only a side before the grant names the lenses, and ignores a saved device', async () => {
    device('Android 10', [lens('', '')]);
    useVoiceStore.setState({ cameraDeviceId: 'from-a-desktop' });
    expect(await resolveCameraSource()).toEqual({ facingMode: 'user' });
  });

  it('mirrors the front camera only', () => {
    device('Android 17');
    expect(isCameraMirrored('user')).toBe(true);
    expect(isCameraMirrored('environment')).toBe(false);
    device('Windows');
    expect(isCameraMirrored('environment')).toBe(true);
  });

  it('is tried again with less after a failure to open', async () => {
    device('Android 17');
    getUserMedia.mockRejectedValueOnce(failure('NotReadableError'));
    const preview = openCameraPreview();
    await vi.runAllTimersAsync();
    expect(await preview).toBe('stream');
    expect(getUserMedia).toHaveBeenLastCalledWith({ video: { facingMode: { ideal: 'user' } } });
  });

  it.each(['NotAllowedError', 'NotFoundError'])('is not asked for again after %s', async (name) => {
    device('Android 17');
    const open = vi.fn(async () => { throw failure(name); });
    await expect(withCameraRetry(open)).rejects.toThrow(name);
    expect(open).toHaveBeenCalledTimes(1);
  });
});

it('keeps the chosen device on a computer, with one try', async () => {
  device('Windows');
  useVoiceStore.setState({ cameraDeviceId: 'webcam' });
  expect(await resolveCameraSource()).toEqual({ deviceId: 'webcam' });
  getUserMedia.mockRejectedValueOnce(failure('NotReadableError'));
  await expect(openCameraPreview()).rejects.toThrow('NotReadableError');
  expect(getUserMedia).toHaveBeenCalledTimes(1);
});

it.each([
  ['NotAllowedError', 'denied'], ['NotReadableError', 'inUse'], ['OverconstrainedError', 'unavailable'],
  ['NotFoundError', 'notFound'], ['AbortError', 'failed'],
])('describes %s as %s', (name, problem) => {
  expect(describeCameraProblem(failure(name))).toBe(problem);
});
