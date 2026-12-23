import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

const setInputDevice = vi.hoisted(() => vi.fn());
vi.mock('../hooks/useWebSocket', () => ({ wsSend: vi.fn() }));
vi.mock('../audio/AudioManager', () => ({
  AudioManager: {
    getInstance: () => ({
      clearInputDenial: vi.fn(),
      resumeContext: vi.fn().mockResolvedValue(undefined),
      setInputDevice,
    }),
  },
}));

const getAndroidPermissions = vi.hoisted(() => vi.fn<() => { microphone: string } | null>(() => null));
vi.mock('../platform/androidHost', () => ({ getAndroidPermissions }));

import { useUIStore } from '../stores/uiStore';
import { useVoiceStore } from '../stores/voiceStore';
import { preArmMicrophone, requestMicPermission } from './voice';
import i18n, { initI18n, setLanguage } from '../i18n';

function failWith(name: string): void {
  const err = new Error(name);
  err.name = name;
  setInputDevice.mockRejectedValueOnce(err);
}

describe('the "Allow microphone" retry', () => {
  beforeEach(async () => {
    await initI18n();
    await setLanguage('de');
    useUIStore.setState({ toasts: [] });
  });
  afterEach(async () => { await setLanguage('en'); });

  it.each([
    ['NotAllowedError', 'voice:micRetry.stillDenied'],
    ['NotFoundError', 'voice:micRetry.notFound'],
    ['AbortError', 'voice:micRetry.failed'],
  ])('says why it failed (%s) in the selected language', async (name, key) => {
    failWith(name);

    await expect(requestMicPermission()).resolves.toBe(false);

    const messages = useUIStore.getState().toasts.map((t) => t.message);
    expect(messages).toEqual([i18n.t(key)]);
    expect(messages[0]).not.toBe(i18n.t(key, { lng: 'en' }));
  });
});

describe('joining a call in the Android app', () => {
  beforeEach(() => {
    setInputDevice.mockReset().mockResolvedValue({});
    useUIStore.setState({ toasts: [] });
  });
  afterEach(() => {
    getAndroidPermissions.mockReturnValue(null);
    useVoiceStore.setState({ micPermissionDenied: false });
  });

  it.each(['denied', 'blocked'])('joins as a listener instead of asking again for a %s microphone', (microphone) => {
    getAndroidPermissions.mockReturnValue({ microphone });
    preArmMicrophone();
    expect(setInputDevice).not.toHaveBeenCalled();
    expect(useVoiceStore.getState().micPermissionDenied).toBe(true);
    expect(useUIStore.getState().toasts).toHaveLength(1);
  });

  it.each(['granted', 'prompt'])('opens a microphone that is %s', (microphone) => {
    getAndroidPermissions.mockReturnValue({ microphone });
    preArmMicrophone();
    expect(setInputDevice).toHaveBeenCalledTimes(1);
    expect(useVoiceStore.getState().micPermissionDenied).toBe(false);
  });
});
