import { act, cleanup, renderHook } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

const audio = vi.hoisted(() => ({
  hasActiveStream: vi.fn(), reacquireDefaultInput: vi.fn(), setInputDevice: vi.fn(), setOutputDevice: vi.fn(),
}));
vi.mock('../audio/AudioManager', () => ({ AudioManager: { getInstance: () => audio } }));

import { useAudioDeviceChanges } from './useAudioDeviceChanges';
import { useVoiceStore } from '../stores/voiceStore';
import { useUIStore } from '../stores/uiStore';

type Device = Pick<MediaDeviceInfo, 'kind' | 'deviceId' | 'groupId' | 'label'>;
const LAPTOP_MIC: Device = { kind: 'audioinput', deviceId: 'mic-laptop', groupId: 'laptop', label: 'Laptop mic' };
const HEADSET_MIC: Device = { kind: 'audioinput', deviceId: 'mic-headset', groupId: 'headset', label: 'Headset mic' };
const LAPTOP_SPEAKER: Device = { kind: 'audiooutput', deviceId: 'out-laptop', groupId: 'laptop', label: 'Laptop speaker' };
const HEADSET_SPEAKER: Device = { kind: 'audiooutput', deviceId: 'out-headset', groupId: 'headset', label: 'Headset speaker' };
const defaultIs = (device: Device): Device => ({ ...device, deviceId: 'default', label: `Default - ${device.label}` });

let devices: Device[];
let media: EventTarget;
const addToast = vi.fn();

async function mounted(): Promise<void> {
  renderHook(() => useAudioDeviceChanges());
  await act(async () => { await vi.advanceTimersByTimeAsync(0); });
}
async function changeDevices(next: Device[]): Promise<void> {
  devices = next;
  await act(async () => {
    media.dispatchEvent(new Event('devicechange'));
    await vi.advanceTimersByTimeAsync(300);
  });
}
const outputToasts = () => addToast.mock.calls.filter(([message]) => /Speaker disconnected/.test(String(message)));

beforeEach(() => {
  vi.useFakeTimers();
  vi.clearAllMocks();
  audio.hasActiveStream.mockReturnValue(true);
  audio.reacquireDefaultInput.mockResolvedValue(undefined);
  audio.setInputDevice.mockResolvedValue(null);
  audio.setOutputDevice.mockResolvedValue(undefined);
  devices = [defaultIs(LAPTOP_MIC), LAPTOP_MIC, HEADSET_MIC, LAPTOP_SPEAKER, HEADSET_SPEAKER];
  media = Object.assign(new EventTarget(), { enumerateDevices: async () => devices });
  Object.defineProperty(navigator, 'mediaDevices', { configurable: true, value: media });
  useVoiceStore.setState({ ...useVoiceStore.getInitialState(), isLiveKitConnected: true, voiceConnectionStatus: 'connected' });
  useUIStore.setState({ addToast });
});
afterEach(() => { cleanup(); vi.useRealTimers(); });

describe('following the system default microphone', () => {
  it('re-acquires the capture when the OS picks another default, and only then', async () => {
    await mounted();
    await changeDevices([...devices, { ...LAPTOP_SPEAKER, deviceId: 'tv', groupId: 'tv', label: 'TV' }]);
    expect(audio.reacquireDefaultInput).not.toHaveBeenCalled();

    await changeDevices([defaultIs(HEADSET_MIC), ...devices.slice(1)]);
    expect(audio.reacquireDefaultInput).toHaveBeenCalledExactlyOnceWith({ groupId: 'headset', label: 'Default - Headset mic' });
  });

  it('leaves a microphone the user picked alone', async () => {
    useVoiceStore.setState({ inputDeviceId: 'mic-laptop' });
    await mounted();
    await changeDevices([defaultIs(HEADSET_MIC), ...devices.slice(1)]);
    expect(audio.reacquireDefaultInput).not.toHaveBeenCalled();
  });

  it.each([
    ['opens a microphone that comes back during a call', {}, 1],
    ['does not capture outside a call', { isLiveKitConnected: false, voiceConnectionStatus: 'disconnected' as const }, 0],
    ['does not ask again after a refusal', { micPermissionDenied: true }, 0],
  ])('%s', async (_name, state, captures) => {
    useVoiceStore.setState(state);
    audio.hasActiveStream.mockReturnValue(false);
    devices = [LAPTOP_SPEAKER];
    await mounted();
    await changeDevices([defaultIs(HEADSET_MIC), HEADSET_MIC, LAPTOP_SPEAKER]);
    expect(audio.setInputDevice).toHaveBeenCalledTimes(captures);
  });
});

describe('losing the chosen speaker', () => {
  it('goes back to the default and says so during a call', async () => {
    useVoiceStore.setState({ outputDeviceId: 'out-headset' });
    await mounted();
    await changeDevices(devices.filter((device) => device !== HEADSET_SPEAKER));
    expect(useVoiceStore.getState().outputDeviceId).toBe('default');
    expect(outputToasts()).toHaveLength(1);
  });

  it('is silent outside a call', async () => {
    useVoiceStore.setState({ outputDeviceId: 'out-headset', isLiveKitConnected: false, voiceConnectionStatus: 'disconnected' });
    await mounted();
    await changeDevices(devices.filter((device) => device !== HEADSET_SPEAKER));
    expect(useVoiceStore.getState().outputDeviceId).toBe('default');
    expect(outputToasts()).toHaveLength(0);
  });
});
