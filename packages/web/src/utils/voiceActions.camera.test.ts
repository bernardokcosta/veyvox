import { beforeEach, describe, expect, it, vi } from 'vitest';

vi.mock('../audio/AudioManager', () => ({ AudioManager: { getInstance: () => ({}) } }));
vi.mock('../hooks/useWebSocket', () => ({ wsSend: vi.fn() }));
const setCameraEnabled = vi.fn(async () => {});
const room = { localParticipant: { setCameraEnabled } };
vi.mock('../hooks/useLiveKit', () => ({ getActiveRoom: vi.fn(() => room) }));
vi.mock('./voice', () => ({ broadcastVoiceStatus: vi.fn(), broadcastDeafenViaLiveKit: vi.fn() }));
vi.mock('./screenShare', () => ({ stopScreenShare: vi.fn() }));
vi.mock('./camera', () => ({ publishCamera: vi.fn(), restartCamera: vi.fn() }));

import { handleCameraAction, selectCameraFacing } from './voiceActions';
import { publishCamera, restartCamera } from './camera';
import { broadcastVoiceStatus } from './voice';
import { useUIStore } from '../stores/uiStore';
import { useVoiceStore } from '../stores/voiceStore';

const failure = (name: string) => Object.assign(new Error(name), { name });
const addToast = vi.fn();

beforeEach(() => {
  vi.clearAllMocks();
  vi.spyOn(console, 'error').mockImplementation(() => {});
  vi.mocked(publishCamera).mockResolvedValue(undefined);
  vi.mocked(restartCamera).mockResolvedValue(undefined as never);
  useVoiceStore.setState({ isCameraOn: false, cameraFacing: 'user' });
  useUIStore.setState({ addToast: addToast as never });
});

describe('handleCameraAction', () => {
  it('ignores a second tap while the camera opens', async () => {
    let open!: () => void;
    vi.mocked(publishCamera).mockReturnValue(new Promise((resolve) => { open = resolve; }));
    const first = handleCameraAction();
    await vi.waitFor(() => expect(publishCamera).toHaveBeenCalled());
    await handleCameraAction();
    open();
    await first;
    expect(useVoiceStore.getState().isCameraOn).toBe(true);
    expect(setCameraEnabled).not.toHaveBeenCalled();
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
    useVoiceStore.setState({ isCameraOn: true });
    await handleCameraAction();
    expect(setCameraEnabled).toHaveBeenCalledWith(false);
    expect(useVoiceStore.getState().isCameraOn).toBe(false);
  });
});

describe('selectCameraFacing', () => {
  it('only remembers the side while the camera is off', async () => {
    await selectCameraFacing('environment');
    expect(useVoiceStore.getState().cameraFacing).toBe('environment');
    expect(restartCamera).not.toHaveBeenCalled();
  });

  it('moves a live camera, and does nothing for the side in use', async () => {
    useVoiceStore.setState({ isCameraOn: true });
    await selectCameraFacing('environment');
    await selectCameraFacing('environment');
    expect(restartCamera).toHaveBeenCalledTimes(1);
  });

  it('goes back to the camera that worked', async () => {
    useVoiceStore.setState({ isCameraOn: true });
    vi.mocked(restartCamera).mockRejectedValueOnce(failure('NotReadableError'));
    await selectCameraFacing('environment');
    expect(useVoiceStore.getState()).toMatchObject({ cameraFacing: 'user', isCameraOn: true });
    expect(restartCamera).toHaveBeenCalledTimes(2);
    expect(addToast).toHaveBeenCalledTimes(1);
  });

  it('turns the camera off when neither side opens', async () => {
    useVoiceStore.setState({ isCameraOn: true });
    vi.mocked(restartCamera).mockRejectedValue(failure('NotReadableError'));
    await selectCameraFacing('environment');
    expect(useVoiceStore.getState().isCameraOn).toBe(false);
  });
});
