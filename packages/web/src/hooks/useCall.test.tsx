import { act, cleanup, renderHook } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { useAuthStore } from '../stores/authStore';
import { useSettingsStore } from '../stores/settingsStore';
import { useSpaceStore } from '../stores/spaceStore';
import { useUIStore } from '../stores/uiStore';
import { useVoiceStore } from '../stores/voiceStore';
import { testUser } from '../test/userFixtures';
import { setCallMedia } from '../voice/currentCall';
import { FakeCall, fakeStream, fakeTrack } from '../voice/testing';
import { useCall } from './useCall';

const audio = vi.hoisted(() => ({
  generation: 1, resumed: new Set<() => void>(), lost: new Set<() => void>(),
  setVoiceGate: vi.fn(), setVoiceProcessing: vi.fn(), setRnnoiseEnabled: vi.fn(async () => {}),
  setInputDevice: vi.fn<(id: string) => Promise<unknown>>(), setInputVolume: vi.fn(), getFreshTrack: vi.fn(),
}));
const calls = vi.hoisted(() => ({
  disconnectCall: vi.fn(async () => {}), requestCameraQuality: vi.fn(async () => {}), switchLiveCamera: vi.fn(async () => {}),
  updateScreenShare: vi.fn(async () => {}), stopGovernor: vi.fn(), startGovernor: vi.fn(),
}));
vi.mock('../audio/AudioManager', () => ({ AudioManager: { getInstance: () => ({
  ...audio,
  getStreamGeneration: () => audio.generation,
  onResumed: (listener: () => void) => { audio.resumed.add(listener); return () => audio.resumed.delete(listener); },
  onInputTrackEnded: (listener: () => void) => { audio.lost.add(listener); return () => audio.lost.delete(listener); },
}) } }));
vi.mock('../voice/callSession', () => ({
  disconnectCall: calls.disconnectCall, receiveMedia: vi.fn(), seatLost: vi.fn(), sessionReplaced: vi.fn(),
}));
vi.mock('../utils/camera', async (original) => ({
  ...await original<typeof import('../utils/camera')>(), requestCameraQuality: calls.requestCameraQuality,
}));
vi.mock('../utils/voiceActions', async (original) => ({
  ...await original<typeof import('../utils/voiceActions')>(), switchLiveCamera: calls.switchLiveCamera,
}));
vi.mock('../utils/screenShare', async (original) => ({
  ...await original<typeof import('../utils/screenShare')>(), updateScreenShare: calls.updateScreenShare,
}));
vi.mock('../utils/screenShareGovernor', () => ({ startScreenShareGovernor: calls.startGovernor }));

const store = () => useVoiceStore.getState();
const failure = (name: string) => Object.assign(new Error(name), { name });
const settle = () => act(async () => { for (let i = 0; i < 20; i += 1) { await Promise.resolve(); } });
const set = async (state: Partial<ReturnType<typeof store>>) => { act(() => useVoiceStore.setState(state)); await settle(); };
const toasts = () => useUIStore.getState().toasts;
const getUserMedia = vi.fn();
let call: FakeCall;
const microphone = () => call.media.sending('microphone');

async function start(): Promise<void> {
  renderHook(() => useCall());
  await settle();
}

beforeEach(() => {
  vi.clearAllMocks();
  vi.spyOn(console, 'error').mockImplementation(() => {});
  vi.spyOn(console, 'warn').mockImplementation(() => {});
  audio.generation = 1;
  audio.getFreshTrack.mockImplementation(() => fakeTrack());
  audio.setInputDevice.mockResolvedValue(null);
  calls.startGovernor.mockReturnValue(calls.stopGovernor);
  getUserMedia.mockReset().mockImplementation(async () => fakeStream(fakeTrack()));
  vi.stubGlobal('navigator', { userAgent: 'Chrome/140', platform: 'Win32', maxTouchPoints: 0, mediaDevices: { getUserMedia, enumerateDevices: async () => [] } });
  useAuthStore.setState({ user: testUser('a') });
  useSettingsStore.setState({ streamingLimits: null });
  useSpaceStore.setState({ spaces: [], channelToSpaceMap: new Map([['voice-1', 'space']]) });
  useUIStore.setState({ toasts: [] });
  useVoiceStore.setState({ ...useVoiceStore.getInitialState(), currentVoiceChannelId: 'voice-1', channelVoiceBitrateKbps: 64 });
  call = new FakeCall();
  setCallMedia(call.media);
});

afterEach(() => {
  cleanup();
  call.media.close();
  setCallMedia(null);
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});

describe('the microphone', () => {
  it('opens the chosen device with its settings and is sent', async () => {
    useVoiceStore.setState({ inputDeviceId: 'usb', inputVolume: 80, rnnoiseEnabled: true, noiseSuppression: false });
    await start();
    expect(audio.setVoiceProcessing).toHaveBeenCalledWith(expect.objectContaining({ noiseSuppression: false }));
    expect(audio.setRnnoiseEnabled).toHaveBeenCalledWith(true);
    expect(audio.setInputDevice).toHaveBeenCalledWith('usb');
    expect(audio.setInputVolume).toHaveBeenCalledWith(80);
    expect(microphone()?.enabled).toBe(true);
  });

  it('is not opened for somebody who joins muted, only when they speak', async () => {
    useVoiceStore.setState({ isMuted: true });
    await start();
    expect(audio.setInputDevice).not.toHaveBeenCalled();
    await set({ isMuted: false });
    expect(microphone()).not.toBeNull();
  });

  it.each([
    ['muted', { isMuted: true }], ['deafened', { isDeafened: true }],
    ['muted by a moderator', { spaceMutedUserIds: new Set(['space:a']) }],
    ['deafened by a moderator', { spaceDeafenedUserIds: new Set(['space:a']) }],
    ['muted by permission', { permissionMutedUserIds: new Set(['space:a']) }],
  ])('is silent at once when %s, and stays the same track', async (_, state) => {
    await start();
    const track = microphone();
    act(() => useVoiceStore.setState(state));
    expect(track?.enabled).toBe(false);
    await set({ isMuted: false, isDeafened: false, spaceMutedUserIds: new Set(), spaceDeafenedUserIds: new Set(), permissionMutedUserIds: new Set() });
    expect(microphone()).toBe(track);
    expect(track?.enabled).toBe(true);
  });

  it('changes under the same call: another device replaces the track, a volume does not', async () => {
    await start();
    const track = microphone();
    await set({ inputVolume: 40 });
    expect(microphone()).toBe(track);

    audio.generation = 2;
    await set({ inputDeviceId: 'usb' });
    expect(microphone()).not.toBe(track);
    expect(track?.readyState).toBe('ended');
  });

  it('is tried again when the browser lets sound start later', async () => {
    audio.getFreshTrack.mockReturnValueOnce(null);
    await start();
    expect(microphone()).toBeNull();
    act(() => audio.resumed.forEach((listener) => listener()));
    await settle();
    expect(microphone()).not.toBeNull();
  });

  it('leaves somebody who refuses it in the call to listen, once told', async () => {
    audio.setInputDevice.mockRejectedValue(failure('NotAllowedError'));
    await start();
    expect(store().micPermissionDenied).toBe(true);
    expect(microphone()).toBeNull();
    expect(toasts()).toHaveLength(1);

    audio.setInputDevice.mockResolvedValue(null);
    await set({ micPermissionDenied: false });
    expect(microphone()).not.toBeNull();
  });

  it('falls back to the default device when the chosen one is gone', async () => {
    audio.setInputDevice.mockImplementation(async (id: string) => {
      if (id === 'usb') {
        throw failure('NotFoundError');
      }
      return null;
    });
    useVoiceStore.setState({ inputDeviceId: 'usb' });
    await start();
    expect(store().inputDeviceId).toBe('default');
    expect(microphone()).not.toBeNull();
    expect(toasts()).toHaveLength(1);
  });

  it('follows the quality of the channel without being sent anew', async () => {
    call.ready();
    await vi.waitFor(() => expect(call.media.state).toBe('connected'));
    await start();
    await vi.waitFor(() => expect(call.send.producers).toHaveLength(1));
    await set({ channelVoiceBitrateKbps: 128 });
    await vi.waitFor(() => expect(call.send.producers[0]!.rtpSender.parameters.encodings[0]).toMatchObject({ maxBitrate: 128_000 }));
    expect(call.send.producers).toHaveLength(1);
  });
});

describe('a microphone that is lost during the call', () => {
  const lose = async () => { act(() => audio.lost.forEach((listener) => listener())); await settle(); };

  it('comes back without a word when the device is still there', async () => {
    await start();
    const track = microphone();
    audio.generation = 2;
    await lose();
    expect(microphone()).not.toBe(track);
    expect(toasts()).toEqual([]);
  });

  it.each([['NotAllowedError', 'default'], ['NotFoundError', 'default'], ['NotReadableError', 'default'], ['NotFoundError', 'usb']])(
    'says so after %s of the device %s', async (name, device) => {
      useVoiceStore.setState({ inputDeviceId: device });
      await start();
      getUserMedia.mockRejectedValue(failure(name));
      await lose();
      expect(toasts()).toHaveLength(1);
      expect(store().inputDeviceId).toBe('default');
    });
});

describe('the camera', () => {
  it('follows the chosen quality and device while it is on', async () => {
    await start();
    await set({ cameraDeviceId: 'cam-2', cameraConfig: { ...store().cameraConfig, height: 540 } });
    expect(calls.requestCameraQuality).not.toHaveBeenCalled();

    await call.media.publish('camera', { track: fakeTrack('video', { deviceId: 'cam-1' }), encodings: [{ maxBitrate: 1 }], sizes: [] });
    await set({ isCameraOn: true });
    expect(calls.requestCameraQuality).toHaveBeenCalledWith(call.media);
    expect(calls.switchLiveCamera).toHaveBeenCalledOnce();
  });

  it('stays where it is when the choice goes back to automatic', async () => {
    await call.media.publish('camera', { track: fakeTrack('video', { deviceId: 'cam-1' }), encodings: [{ maxBitrate: 1 }], sizes: [] });
    useVoiceStore.setState({ isCameraOn: true, cameraDeviceId: 'cam-1' });
    await start();
    await set({ cameraDeviceId: null });
    expect(calls.switchLiveCamera).not.toHaveBeenCalled();
  });
});

describe('the screen share', () => {
  it('follows its settings, one change after the other, the last one last', async () => {
    let finish: () => void = () => {};
    calls.updateScreenShare.mockImplementationOnce(() => new Promise<void>((resolve) => { finish = resolve; }));
    await start();
    await set({ isScreenSharing: true });
    act(() => store().setScreenShareConfig({ fps: 30 }));
    act(() => store().setScreenShareConfig({ fps: 60 }));
    await settle();
    expect(calls.updateScreenShare).toHaveBeenCalledTimes(1);
    finish();
    await settle();
    expect(calls.updateScreenShare).toHaveBeenCalledTimes(2);
  });

  it('is watched for overload only while it runs', async () => {
    await start();
    expect(calls.startGovernor).not.toHaveBeenCalled();
    await set({ isScreenSharing: true });
    expect(calls.startGovernor).toHaveBeenCalledOnce();
    await set({ isScreenSharing: false });
    expect(calls.stopGovernor).toHaveBeenCalledOnce();
  });
});

it('sets the voice gate without a call too, and off with push to talk', async () => {
  setCallMedia(null);
  await start();
  expect(audio.setVoiceGate).toHaveBeenCalledTimes(1);
  await set({ pttActive: true });
  expect(audio.setVoiceGate).toHaveBeenCalledTimes(2);
  expect(microphone()).toBeNull();
});

it('leaves the call with the app', async () => {
  const { unmount } = renderHook(() => useCall());
  unmount();
  expect(calls.disconnectCall).toHaveBeenCalledOnce();
});
