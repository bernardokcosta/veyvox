import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { useVoiceStore } from '../stores/voiceStore';
import { useUIStore } from '../stores/uiStore';
import { endTrack, FakeCall, fakeStream, fakeTrack } from '../voice/testing';
import {
  publishScreenShare,
  stopScreenShare,
  syncScreenShareAudio,
  canAddScreenShareAudioLater,
} from './screenShare';

/**
 * The System Audio toggle while a share is live (#301). The toggle used to be
 * read only when the capture was taken, so turning it off kept sending audio
 * and turning it on never started it. These pin what each state of the live
 * share does with a toggle change.
 */

vi.mock('./voice', () => ({ broadcastVoiceStatus: vi.fn() }));
vi.mock('../audio/AudioManager', () => ({ AudioManager: { getInstance: () => ({}) } }));
vi.mock('../stores/settingsStore', () => ({
  getStreamingLimits: () => ({
    minBitrateKbps: 500,
    maxBitrateKbps: 20_000,
    allowCustomBitrate: true,
    bitrateMatrixOverrides: null,
    allowedResolutions: [540, 720, 1080, 1440, 2160, 'native'],
    allowedFramerates: [30, 45, 60, 75, 90, 120],
  }),
}));

let call: FakeCall;
const published = () => call.media.sending('screen_audio');
const sharedAudio = () => useVoiceStore.getState().screenShareAudio;

function setShareAudio(shareAudio: boolean): void {
  useVoiceStore.getState().setScreenShareConfig({ shareAudio });
}

const getDisplayMedia = vi.fn();
const DESKTOP_SOURCE = { sourceId: 'screen:0:0', pickerMode: 'app' } as const;

function installDesktop(): ReturnType<typeof vi.fn> {
  const preselectScreenSource = vi.fn().mockResolvedValue(undefined);
  installElectron({ preselectScreenSource } as Partial<VeyvoxElectronAPI>);
  return preselectScreenSource;
}

function installElectron(api: Partial<VeyvoxElectronAPI> | null): void {
  if (api) (window as { veyvox?: unknown }).veyvox = api;
  else delete (window as { veyvox?: unknown }).veyvox;
}

beforeEach(() => {
  vi.clearAllMocks();
  call = new FakeCall();
  installElectron(null);
  Object.defineProperty(navigator, 'mediaDevices', { configurable: true, value: { getDisplayMedia } });
  useVoiceStore.setState({
    ...useVoiceStore.getInitialState(),
    screenShareConfig: { height: 1080, fps: 60, mode: 'gaming', customBitrateKbps: null, shareAudio: true, codec: 'vp9' },
  });
  useUIStore.setState({ toasts: [] });
});

afterEach(() => {
  installElectron(null);
});

describe('starting a share honours the toggle as it stands at Start', () => {
  it('does not publish captured audio when the toggle was turned off after picking', async () => {
    const audio = fakeTrack('audio');
    setShareAudio(false);

    await publishScreenShare(call.media, fakeStream(fakeTrack('video'), audio));

    expect(published()).toBeNull();
    // Held, not stopped: turning the toggle back on can publish it again.
    expect(audio.readyState).toBe('live');
    expect(sharedAudio()).toBe('held');
  });

  it('reports the audio as published when it went out with the video', async () => {
    await publishScreenShare(call.media, fakeStream(fakeTrack('video'), fakeTrack('audio')));
    expect(sharedAudio()).toBe('published');
  });
});

describe('turning System Audio off mid-stream', () => {
  it('withdraws the audio publication and keeps the capture for later', async () => {
    const audio = fakeTrack('audio');
    await publishScreenShare(call.media, fakeStream(fakeTrack('video'), audio));

    setShareAudio(false);
    await syncScreenShareAudio(call.media);

    expect(published()).toBeNull();
    expect(audio.readyState).toBe('live');
    // The video keeps running: no restart for an audio change.
    expect(call.media.sending('screen')).not.toBeNull();
    expect(sharedAudio()).toBe('held');
  });

  it('publishes the same capture again when turned back on', async () => {
    const audio = fakeTrack('audio');
    await publishScreenShare(call.media, fakeStream(fakeTrack('video'), audio));
    setShareAudio(false);
    await syncScreenShareAudio(call.media);

    setShareAudio(true);
    await syncScreenShareAudio(call.media);

    expect(published()).toBe(audio);
    expect(getDisplayMedia).not.toHaveBeenCalled();
    expect(sharedAudio()).toBe('published');
  });
});

describe('turning System Audio on for a share that started without it', () => {
  it('captures loopback audio for the same source on the desktop app and publishes it', async () => {
    const preselectScreenSource = installDesktop();
    setShareAudio(false);
    await publishScreenShare(call.media, fakeStream(fakeTrack('video')), DESKTOP_SOURCE);
    expect(sharedAudio()).toBe('acquirable');

    const extraVideo = fakeTrack('video');
    const loopback = fakeTrack('audio');
    getDisplayMedia.mockResolvedValue(fakeStream(extraVideo, loopback));
    setShareAudio(true);
    await syncScreenShareAudio(call.media);

    expect(preselectScreenSource).toHaveBeenCalledWith('screen:0:0', true);
    expect(getDisplayMedia).toHaveBeenCalledWith(expect.objectContaining({
      audio: expect.objectContaining({ restrictOwnAudio: true, channelCount: 2 }),
    }));
    // The second capture exists only for its audio.
    expect(extraVideo.readyState).toBe('ended');
    expect(published()).toBe(loopback);
    expect(sharedAudio()).toBe('published');
  });

  it('turns the toggle back off and says so when the capture fails', async () => {
    installDesktop();
    setShareAudio(false);
    await publishScreenShare(call.media, fakeStream(fakeTrack('video')), DESKTOP_SOURCE);

    getDisplayMedia.mockRejectedValue(new DOMException('loopback unsupported', 'NotReadableError'));
    setShareAudio(true);
    await syncScreenShareAudio(call.media);

    expect(published()).toBeNull();
    expect(useVoiceStore.getState().screenShareConfig.shareAudio).toBe(false);
    expect(sharedAudio()).toBe('acquirable');
    expect(useUIStore.getState().toasts.map((t) => t.message)).toContain('Could not add system audio to the stream.');
  });

  it('does not prompt again in a browser, where audio is granted only with the capture', async () => {
    setShareAudio(false);
    await publishScreenShare(call.media, fakeStream(fakeTrack('video')), { sourceId: null, pickerMode: null });
    expect(sharedAudio()).toBe('unavailable');

    setShareAudio(true);
    await syncScreenShareAudio(call.media);

    expect(getDisplayMedia).not.toHaveBeenCalled();
    expect(published()).toBeNull();
    expect(sharedAudio()).toBe('unavailable');
  });

  it('drops a capture that arrives after the toggle was turned off again', async () => {
    installDesktop();
    setShareAudio(false);
    await publishScreenShare(call.media, fakeStream(fakeTrack('video')), DESKTOP_SOURCE);

    const loopback = fakeTrack('audio');
    getDisplayMedia.mockImplementation(async () => {
      setShareAudio(false);
      return fakeStream(fakeTrack('video'), loopback);
    });
    setShareAudio(true);
    await syncScreenShareAudio(call.media);

    expect(published()).toBeNull();
    // The desktop app can take it again silently, so it keeps nothing captured.
    expect(loopback.readyState).toBe('ended');
    expect(sharedAudio()).toBe('acquirable');
  });

  it('gives up on a capture that hangs, and stops it if it arrives late', async () => {
    vi.useFakeTimers();
    try {
      installDesktop();
      setShareAudio(false);
      await publishScreenShare(call.media, fakeStream(fakeTrack('video')), DESKTOP_SOURCE);

      let deliver!: (stream: MediaStream) => void;
      getDisplayMedia.mockReturnValue(new Promise<MediaStream>((resolve) => { deliver = resolve; }));
      setShareAudio(true);
      const syncing = syncScreenShareAudio(call.media);
      await vi.advanceTimersByTimeAsync(10_000);
      await syncing;

      expect(useVoiceStore.getState().screenShareConfig.shareAudio).toBe(false);
      expect(sharedAudio()).toBe('acquirable');
      expect(useUIStore.getState().toasts.map((t) => t.message)).toContain('Could not add system audio to the stream.');

      const late = fakeTrack('audio');
      deliver(fakeStream(fakeTrack('video'), late));
      await vi.advanceTimersByTimeAsync(0);
      expect(late.readyState).toBe('ended');
      expect(published()).toBeNull();
    } finally {
      vi.useRealTimers();
    }
  });
});

describe('turning System Audio off on the desktop app', () => {
  it('stops the capture rather than keeping it, and captures again when turned on', async () => {
    installDesktop();
    const audio = fakeTrack('audio');
    await publishScreenShare(call.media, fakeStream(fakeTrack('video'), audio), DESKTOP_SOURCE);

    setShareAudio(false);
    await syncScreenShareAudio(call.media);

    expect(audio.readyState).toBe('ended');
    expect(sharedAudio()).toBe('acquirable');

    const loopback = fakeTrack('audio');
    getDisplayMedia.mockResolvedValue(fakeStream(fakeTrack('video'), loopback));
    setShareAudio(true);
    await syncScreenShareAudio(call.media);
    expect(published()).toBe(loopback);
  });

  it('does not keep audio captured before Start when the toggle is off at Start', async () => {
    installDesktop();
    const audio = fakeTrack('audio');
    setShareAudio(false);
    await publishScreenShare(call.media, fakeStream(fakeTrack('video'), audio), DESKTOP_SOURCE);
    expect(audio.readyState).toBe('ended');
    expect(sharedAudio()).toBe('acquirable');
  });
});

describe('audio that leaves the publication by itself', () => {
  it('turns the switch off', async () => {
    const audio = fakeTrack('audio');
    await publishScreenShare(call.media, fakeStream(fakeTrack('video'), audio));
    endTrack(audio);
    expect(published()).toBeNull();
    expect(sharedAudio()).toBe('unavailable');
  });
});

describe('a withdrawn capture ends with the share', () => {
  it('is stopped by an explicit stop', async () => {
    const audio = fakeTrack('audio');
    setShareAudio(false);
    await publishScreenShare(call.media, fakeStream(fakeTrack('video'), audio));

    stopScreenShare(call.media);

    expect(audio.readyState).toBe('ended');
    expect(sharedAudio()).toBeNull();
  });

  it('is stopped when the OS stop bar ends the share', async () => {
    const audio = fakeTrack('audio');
    setShareAudio(false);
    await publishScreenShare(call.media, fakeStream(fakeTrack('video'), audio));

    endTrack(call.media.sending('screen')!);

    expect(audio.readyState).toBe('ended');
    expect(sharedAudio()).toBeNull();
  });
});

describe('published audio ends with the share when the video ends by itself', () => {
  // Audio added mid-stream comes from a second capture that does not end with
  // the shared window, so it used to stay published with no control to stop it.
  it('unpublishes and stops audio added mid-stream', async () => {
    installDesktop();
    setShareAudio(false);
    await publishScreenShare(call.media, fakeStream(fakeTrack('video')), DESKTOP_SOURCE);
    const loopback = fakeTrack('audio');
    getDisplayMedia.mockResolvedValue(fakeStream(fakeTrack('video'), loopback));
    setShareAudio(true);
    await syncScreenShareAudio(call.media);
    expect(published()).toBe(loopback);

    endTrack(call.media.sending('screen')!);
    await Promise.resolve();

    expect(published()).toBeNull();
    expect(loopback.readyState).toBe('ended');
    expect(useVoiceStore.getState().isScreenSharing).toBe(false);
    expect(sharedAudio()).toBeNull();
  });

  it('unpublishes audio that came with the capture too', async () => {
    const audio = fakeTrack('audio');
    await publishScreenShare(call.media, fakeStream(fakeTrack('video'), audio));

    endTrack(call.media.sending('screen')!);

    expect(published()).toBeNull();
    expect(audio.readyState).toBe('ended');
  });
});

describe('canAddScreenShareAudioLater (the setup screen asks it before Start)', () => {
  it('is true for a source the desktop app listed and can preselect', () => {
    installElectron({ preselectScreenSource: vi.fn() } as Partial<VeyvoxElectronAPI>);
    expect(canAddScreenShareAudioLater('window:42:0', 'app')).toBe(true);
  });

  it('is false without a listed source (portal or prompted capture)', () => {
    installElectron({ preselectScreenSource: vi.fn() } as Partial<VeyvoxElectronAPI>);
    expect(canAddScreenShareAudioLater(null, 'app')).toBe(false);
  });

  it('is false on a desktop build too old to preselect', () => {
    installElectron({} as Partial<VeyvoxElectronAPI>);
    expect(canAddScreenShareAudioLater('screen:0:0', 'app')).toBe(false);
  });

  it('is false when the system picker chose (Wayland, or a guess about XWayland)', () => {
    installElectron({ preselectScreenSource: vi.fn() } as Partial<VeyvoxElectronAPI>);
    expect(canAddScreenShareAudioLater('screen:0:0', 'system')).toBe(false);
    expect(canAddScreenShareAudioLater('screen:0:0', null)).toBe(false);
  });

  it('is false in a browser', () => {
    expect(canAddScreenShareAudioLater('screen:0:0', 'app')).toBe(false);
  });
});
