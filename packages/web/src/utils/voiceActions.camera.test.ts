import { beforeEach, describe, expect, it, vi } from 'vitest';

vi.mock('../audio/AudioManager', () => ({ AudioManager: { getInstance: () => ({}) } }));
vi.mock('../hooks/useWebSocket', () => ({ wsSend: vi.fn() }));
vi.mock('./voice', () => ({ broadcastVoiceStatus: vi.fn() }));
vi.mock('./cameraSource', async (original) => ({ ...await original<typeof import('./cameraSource')>(), openCameraPreview: vi.fn() }));
vi.mock('./screenShare', () => ({ stopScreenShare: vi.fn() }));
vi.mock('./camera', () => ({ publishCamera: vi.fn(), switchCamera: vi.fn() }));

import { endTrack, FakeCall, fakeStream, fakeTrack } from '../voice/testing';
import { setCallMedia } from '../voice/currentCall';
import { handleCameraAction, selectCameraFacing, switchLiveCamera } from './voiceActions';
import { publishCamera, switchCamera } from './camera';
import { openCameraPreview } from './cameraSource';
import { broadcastVoiceStatus } from './voice';
import { useUIStore } from '../stores/uiStore';
import { useVoiceStore } from '../stores/voiceStore';

const failure = (name: string) => Object.assign(new Error(name), { name });
const addToast = vi.fn();
let call: FakeCall;

/** What the camera module does: it sends the picture and hands it over. */
async function send(): Promise<MediaStreamTrack> {
  const track = fakeTrack('video', { deviceId: 'cam-1' });
  await call.media.publish('camera', { track, encodings: [{ maxBitrate: 1 }], sizes: [] });
  return track;
}

beforeEach(() => {
  vi.clearAllMocks();
  vi.spyOn(console, 'error').mockImplementation(() => {});
  call = new FakeCall();
  setCallMedia(call.media);
  vi.mocked(publishCamera).mockImplementation(send);
  vi.mocked(switchCamera).mockImplementation(send);
  useVoiceStore.setState({ isCameraOn: false, cameraFacing: 'user', cameraDeviceId: null });
  useUIStore.setState({ addToast: addToast as never });
});

describe('handleCameraAction', () => {
  it('ignores a second tap while the camera opens', async () => {
    let open!: () => void;
    vi.mocked(publishCamera).mockReturnValue(new Promise((resolve) => { open = () => { void send().then(resolve); }; }));
    const first = handleCameraAction();
    await vi.waitFor(() => expect(publishCamera).toHaveBeenCalled());
    await handleCameraAction();
    open();
    await first;
    expect(useVoiceStore.getState().isCameraOn).toBe(true);
    expect(call.media.sending('camera')).not.toBeNull();
    expect(broadcastVoiceStatus).toHaveBeenCalledTimes(1);
  });

  it('says why the camera did not open, and can be tried again', async () => {
    vi.mocked(publishCamera).mockRejectedValueOnce(failure('NotReadableError'));
    await handleCameraAction();
    expect(useVoiceStore.getState().isCameraOn).toBe(false);
    expect(addToast).toHaveBeenCalledWith(expect.any(String), 'warning');
    await handleCameraAction();
    expect(useVoiceStore.getState().isCameraOn).toBe(true);
  });

  it('turns a live camera off', async () => {
    await handleCameraAction();
    const track = call.media.sending('camera')!;
    await handleCameraAction();
    expect(track.readyState).toBe('ended');
    expect(call.media.sending('camera')).toBeNull();
    expect(useVoiceStore.getState().isCameraOn).toBe(false);
  });
});

describe('a call that is left while the camera opens', () => {
  it('ends with the camera off', async () => {
    let track!: MediaStreamTrack;
    vi.mocked(publishCamera).mockImplementation(async () => {
      call.media.close();
      setCallMedia(null);
      track = await send();
      return track;
    });
    await handleCameraAction();
    expect(track.readyState).toBe('ended');
    expect(useVoiceStore.getState().isCameraOn).toBe(false);
  });
});

describe('a camera that ends by itself', () => {
  it.each([
    'NotAllowedError', 'NotFoundError',
  ])('is turned off with the reason after %s', async (name) => {
    vi.mocked(openCameraPreview).mockRejectedValue(failure(name));
    await handleCameraAction();
    endTrack(call.media.sending('camera')!);
    await vi.waitFor(() => expect(useVoiceStore.getState().isCameraOn).toBe(false));
    expect(call.media.sending('camera')).toBeNull();
    expect(addToast).toHaveBeenCalledTimes(1);
  });

  it('is left alone when another one took its place while the reason was looked for', async () => {
    let answer!: (stream: MediaStream) => void;
    vi.mocked(openCameraPreview).mockReturnValue(new Promise((resolve) => { answer = resolve; }));
    await handleCameraAction();
    endTrack(call.media.sending('camera')!);
    const next = await send();
    const probe = fakeTrack('video');
    answer(fakeStream(probe));
    await vi.waitFor(() => expect(probe.readyState).toBe('ended'));
    expect(call.media.sending('camera')).toBe(next);
    expect(useVoiceStore.getState().isCameraOn).toBe(true);
  });
});

describe('switchLiveCamera', () => {
  it('moves the live camera to the chosen device, once', async () => {
    await handleCameraAction();
    useVoiceStore.setState({ cameraDeviceId: 'cam-1' });
    await switchLiveCamera();
    expect(switchCamera).not.toHaveBeenCalled();
    useVoiceStore.setState({ cameraDeviceId: 'cam-2' });
    await switchLiveCamera();
    expect(switchCamera).toHaveBeenCalledOnce();
  });

  it('goes back to the live device in the settings when the chosen one does not open', async () => {
    await handleCameraAction();
    useVoiceStore.setState({ cameraDeviceId: 'cam-2' });
    vi.mocked(switchCamera).mockRejectedValueOnce(failure('NotReadableError'));
    await switchLiveCamera();
    expect(useVoiceStore.getState()).toMatchObject({ cameraDeviceId: 'cam-1', isCameraOn: true });
  });
});

describe('selectCameraFacing', () => {
  it('only remembers the side while the camera is off', async () => {
    await selectCameraFacing('environment');
    expect(useVoiceStore.getState().cameraFacing).toBe('environment');
    expect(switchCamera).not.toHaveBeenCalled();
  });

  it('moves a live camera, and does nothing for the side in use', async () => {
    useVoiceStore.setState({ isCameraOn: true });
    await selectCameraFacing('environment');
    await selectCameraFacing('environment');
    expect(switchCamera).toHaveBeenCalledTimes(1);
  });

  it('goes back to the camera that worked', async () => {
    useVoiceStore.setState({ isCameraOn: true });
    vi.mocked(switchCamera).mockRejectedValueOnce(failure('NotReadableError'));
    await selectCameraFacing('environment');
    expect(useVoiceStore.getState()).toMatchObject({ cameraFacing: 'user', isCameraOn: true });
    expect(switchCamera).toHaveBeenCalledTimes(2);
    expect(addToast).toHaveBeenCalledTimes(1);
  });

  it('turns the camera off when neither side opens', async () => {
    useVoiceStore.setState({ isCameraOn: true });
    vi.mocked(switchCamera).mockRejectedValue(failure('NotReadableError'));
    await selectCameraFacing('environment');
    expect(useVoiceStore.getState().isCameraOn).toBe(false);
  });
});
