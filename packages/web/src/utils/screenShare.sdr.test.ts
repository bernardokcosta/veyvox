import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { useVoiceStore } from '../stores/voiceStore';
import { useUIStore } from '../stores/uiStore';
import { stageScreenCapture, stopStagedCapture, applyStagedCaptureConfig, publishScreenShare, stopScreenShare,
  endScreenShare } from './screenShare';
import { FakeCall } from '../voice/testing';

const sdr = vi.hoisted(() => ({
  acquireSdrScreenCapture: vi.fn(), configureSdrScreenCapture: vi.fn(), disposeSdrScreenCapture: vi.fn(),
  getSdrCaptureCapability: vi.fn(), isSdrScreenCapture: vi.fn(),
}));
vi.mock('./sdrScreenCapture', async (original) => ({ ...await original<typeof import('./sdrScreenCapture')>(), ...sdr }));
vi.mock('./systemAudioSource', () => ({ acquireAppExcludedSystemAudio: vi.fn(async () => null) }));
vi.mock('./voice', () => ({ broadcastVoiceStatus: vi.fn() }));
vi.mock('../audio/AudioManager', () => ({ AudioManager: { getInstance: () => ({}) } }));

function stream(kind: 'raw' | 'sdr') {
  const video = { kind: 'video', id: kind, readyState: 'live', contentHint: '',
    stop: vi.fn(() => { video.readyState = 'ended'; }), applyConstraints: vi.fn(), addEventListener: vi.fn(), removeEventListener: vi.fn(), getSettings: () => ({ width: 1920, height: 1080 }) };
  const audio = { kind: 'audio', readyState: 'live', contentHint: '', addEventListener: vi.fn(), removeEventListener: vi.fn(), getSettings: () => ({}), stop: vi.fn(() => { audio.readyState = 'ended'; }) };
  const value = { getVideoTracks: () => [video], getAudioTracks: () => [audio], getTracks: () => [video, audio] } as unknown as MediaStream;
  return { value, video, audio };
}

let raw: ReturnType<typeof stream>;
let corrected: ReturnType<typeof stream>;
let getDisplayMedia: ReturnType<typeof vi.fn>;
beforeEach(() => {
  raw = stream('raw'); corrected = stream('sdr');
  sdr.acquireSdrScreenCapture.mockReset().mockResolvedValue(corrected.value);
  sdr.configureSdrScreenCapture.mockReset().mockResolvedValue(false);
  sdr.disposeSdrScreenCapture.mockReset();
  sdr.getSdrCaptureCapability.mockReset().mockResolvedValue({ supported: true });
  sdr.isSdrScreenCapture.mockReset().mockImplementation((value) => value === corrected.value);
  getDisplayMedia = vi.fn(async () => raw.value);
  Object.defineProperty(navigator, 'mediaDevices', { configurable: true, value: { getDisplayMedia } });
  useVoiceStore.setState({ isScreenSharing: false, screenShareSdr: false, screenShareConfig: {
    height: 1080, fps: 60, mode: 'gaming', customBitrateKbps: null, shareAudio: true, codec: 'vp9', forceSdr: true,
  } });
  vi.useFakeTimers();
});
afterEach(() => { vi.useRealTimers(); vi.restoreAllMocks(); });

describe('Force SDR screen-share lifecycle wiring', () => {
  it('blocks a saved Windows SDR choice on an old host before raw video or audio acquisition', async () => {
    const previous = window.veyvox;
    window.veyvox = { platform: 'win32' } as VeyvoxElectronAPI;
    sdr.getSdrCaptureCapability.mockResolvedValueOnce({ supported: false, reason: 'bridge' });
    try {
      await expect(stageScreenCapture()).rejects.toMatchObject({ reason: 'unsupported' });
      expect(getDisplayMedia).not.toHaveBeenCalled();
      expect(sdr.acquireSdrScreenCapture).not.toHaveBeenCalled();
      expect(useVoiceStore.getState().screenShareConfig.forceSdr).toBe(true);
    } finally { if (previous) window.veyvox = previous; else delete window.veyvox; }
  });
  it('stages only corrected video and forwards capture constraints/cancellation without another microphone capture', async () => {
    const abort = new AbortController();
    expect(await stageScreenCapture({ forceSdr: true, signal: abort.signal })).toBe(corrected.value);
    expect(sdr.acquireSdrScreenCapture).toHaveBeenCalledWith(raw.value, { width: 1920, height: 1080, frameRate: 60 }, abort.signal);
    expect(corrected.video.contentHint).toBe('motion');
    expect(getDisplayMedia).toHaveBeenCalledOnce();
  });

  it('keeps ordinary capture unchanged when disabled or unavailable without overwriting the saved preference', async () => {
    useVoiceStore.getState().setScreenShareConfig({ forceSdr: false });
    expect(await stageScreenCapture()).toBe(raw.value);
    expect(sdr.acquireSdrScreenCapture).not.toHaveBeenCalled();
    useVoiceStore.getState().setScreenShareConfig({ forceSdr: true });
    sdr.getSdrCaptureCapability.mockResolvedValueOnce({ supported: false, reason: 'platform' });
    expect(await stageScreenCapture()).toBe(raw.value);
    expect(useVoiceStore.getState().screenShareConfig.forceSdr).toBe(true);
  });

  it('never returns a raw-video fallback when an explicitly enabled conversion fails', async () => {
    const { SdrCaptureError } = await import('./sdrScreenCapture');
    sdr.acquireSdrScreenCapture.mockRejectedValueOnce(new SdrCaptureError('source-color-unsupported'));
    await expect(stageScreenCapture({ forceSdr: true })).rejects.toThrow();
    expect(raw.video.stop).toHaveBeenCalledOnce(); expect(raw.audio.stop).toHaveBeenCalledOnce();
  });

  it('asks to reselect the source instead of disabling Force SDR after the corrected track ends', async () => {
    const toast = vi.spyOn(useUIStore.getState(), 'addToast');
    await stageScreenCapture({ forceSdr: true });
    const listener = corrected.video.addEventListener.mock.calls.find(([type]) => type === 'ended');
    expect(listener?.[2]).toEqual({ once: true });
    const onEnded = listener?.[1] as (event: Event) => void;
    onEnded(new Event('ended'));
    expect(toast).toHaveBeenCalledExactlyOnceWith(
      'SDR capture ended. Select the source again to keep sharing with Force SDR.', 'warning', 8000,
    );
    expect(useVoiceStore.getState().screenShareConfig.forceSdr).toBe(true);
    expect(getDisplayMedia).toHaveBeenCalledOnce();
  });

  it('routes staged settings through the owning native adapter instead of browser constraints', async () => {
    sdr.configureSdrScreenCapture.mockResolvedValueOnce(true);
    await applyStagedCaptureConfig(corrected.value);
    expect(sdr.configureSdrScreenCapture).toHaveBeenCalledWith(corrected.value, { width: 1920, height: 1080, frameRate: 60 });
    expect(corrected.video.applyConstraints).not.toHaveBeenCalled();
  });

  it('explicitly disposes native ownership on a cancelled staged preview', () => {
    stopStagedCapture(corrected.value);
    expect(sdr.disposeSdrScreenCapture).toHaveBeenCalledWith(corrected.value);
    expect(corrected.video.stop).toHaveBeenCalledOnce(); expect(corrected.audio.stop).toHaveBeenCalledOnce();
  });

  it('sends the corrected picture of the preview, records the mode and gives the capture back at the end', async () => {
    const { media } = new FakeCall();
    expect(await publishScreenShare(media, corrected.value)).toBe(true);
    expect(media.sending('screen')).toBe(corrected.video);
    expect(useVoiceStore.getState().screenShareSdr).toBe(true);

    stopScreenShare(media);
    expect(sdr.disposeSdrScreenCapture).toHaveBeenCalledWith(corrected.value);
    expect(useVoiceStore.getState().screenShareSdr).toBe(false);
  });

  it('gives the capture back when the call ends while the share starts, and never shows it as live', async () => {
    const call = new FakeCall();
    call.ready();
    await vi.waitFor(() => expect(call.media.state).toBe('connected'));
    const pending = publishScreenShare(call.media, corrected.value);
    endScreenShare(call.media, { announce: false });

    expect(sdr.disposeSdrScreenCapture).toHaveBeenCalledWith(corrected.value);
    expect(await pending).toBe(false);
    expect(useVoiceStore.getState().isScreenSharing).toBe(false);
    expect([call.media.sending('screen'), call.media.sending('screen_audio')]).toEqual([null, null]);
  });

  it('keeps the capture while the call connects again', async () => {
    const call = new FakeCall();
    call.ready();
    await vi.waitFor(() => expect(call.media.state).toBe('connected'));
    await publishScreenShare(call.media, corrected.value);
    call.ready();
    await vi.waitFor(() => expect(call.transports).toHaveLength(2));

    expect(sdr.disposeSdrScreenCapture).not.toHaveBeenCalled();
    expect(call.media.sending('screen')).toBe(corrected.video);
    stopScreenShare(call.media);
  });
});
