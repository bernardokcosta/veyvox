import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import type { InstanceStreamingLimits } from '@veyvox/shared';
import { StreamQualityControls } from './StreamQualityControls';
import * as controls from './StreamQualityControls';
import { useVoiceStore } from '../../stores/voiceStore';
import { useSettingsStore } from '../../stores/settingsStore';
import { resetSystemAudioCapabilityForTests } from '../../utils/systemAudioNote';

vi.mock('../../audio/AudioManager', () => ({
  AudioManager: { getInstance: () => ({}) },
}));

const HOME_LIMITS: InstanceStreamingLimits = {
  maxBitrateKbps: 20000,
  minBitrateKbps: 500,
  bitrateStepKbps: 500,
  allowedResolutions: [540, 720, 1080, 1440],
  allowedFramerates: [30, 60, 120],
  maxResolution: 1440,
  maxFramerate: 120,
  bitrateMatrixOverrides: null,
  allowCustomBitrate: true,
};

const REMOTE_LIMITS: InstanceStreamingLimits = {
  ...HOME_LIMITS,
  maxBitrateKbps: 3000,
  allowedResolutions: [540, 720],
  allowedFramerates: [30],
  maxResolution: 720,
  maxFramerate: 30,
  allowCustomBitrate: false,
};

beforeEach(() => {
  useSettingsStore.setState({ streamingLimits: REMOTE_LIMITS });
  useVoiceStore.setState({
    isScreenSharing: false,
    screenShareConfig: { height: 720, fps: 30, mode: 'gaming', customBitrateKbps: null, shareAudio: false, codec: 'vp9' },
  });
});

describe('StreamQualityControls for the current instance', () => {
  it('offers only what the current instance allows', () => {
    render(<StreamQualityControls />);
    expect(screen.getByRole('button', { name: '720p' })).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: '1080p' })).not.toBeInTheDocument();
    expect(screen.queryByRole('button', { name: '60' })).not.toBeInTheDocument();
    // The host turned custom bitrates off, so there is no Custom pill.
    expect(screen.queryByRole('button', { name: 'Custom' })).not.toBeInTheDocument();
  });

  it('uses the native custom-bitrate policy message with no alternate-host subtitle', () => {
    render(<StreamQualityControls />);
    expect(screen.getByText('Custom bitrate disabled by administrator')).toBeInTheDocument();
    expect(controls).not.toHaveProperty('StreamHostSubtitle');
  });

  it('highlights the effective values and leaves the saved settings alone', () => {
    const saved = { height: 1080, fps: 60, mode: 'gaming', customBitrateKbps: null, shareAudio: false, codec: 'vp9' } as const;
    useVoiceStore.setState({ screenShareConfig: { ...saved } });
    render(<StreamQualityControls />);
    expect(screen.getByRole('button', { name: '720p' })).toHaveAttribute('aria-pressed', 'true');
    expect(screen.getByRole('button', { name: '30' })).toHaveAttribute('aria-pressed', 'true');
    expect(useVoiceStore.getState().screenShareConfig).toEqual(saved);
  });

  it('saves only what the user clicks', () => {
    useVoiceStore.setState({
      screenShareConfig: { height: 1080, fps: 60, mode: 'gaming', customBitrateKbps: null, shareAudio: false, codec: 'vp9' },
    });
    render(<StreamQualityControls />);
    fireEvent.click(screen.getByRole('button', { name: '540p' }));
    expect(useVoiceStore.getState().screenShareConfig).toMatchObject({ height: 540, fps: 60 });
  });

  it('reacts to an updated local streaming policy', () => {
    useSettingsStore.setState({ streamingLimits: HOME_LIMITS });
    render(<StreamQualityControls />);
    expect(screen.getByRole('button', { name: '1440p' })).toBeInTheDocument();
  });
});

describe('the choice of a codec', () => {
  afterEach(() => vi.unstubAllGlobals());

  it('offers no H.265, which most viewers cannot play', () => {
    render(<StreamQualityControls />);
    expect(screen.getByRole('button', { name: 'H264' })).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: /H265/ })).not.toBeInTheDocument();
  });

  it('selects automatic 1080p60 without clearing Force SDR or system audio, then fits the current host', () => {
    vi.stubGlobal('RTCRtpSender', { getCapabilities: () => ({ codecs: [{ mimeType: 'video/H264' }] }) });
    useVoiceStore.getState().setScreenShareConfig({ height: 540, fps: 30, customBitrateKbps: 2100, codec: 'vp9', shareAudio: true, forceSdr: true });
    render(<StreamQualityControls />);
    const auto = screen.getByRole('button', { name: 'Automatic quality' });
    fireEvent.click(auto);
    expect(auto).toHaveAttribute('aria-pressed', 'true');
    expect(screen.getByRole('button', { name: '720p' })).toHaveAttribute('aria-pressed', 'true');
    expect(screen.getByRole('button', { name: '30' })).toHaveAttribute('aria-pressed', 'true');
    expect(screen.getByText('Recommended codec: H264')).toBeInTheDocument();
    expect(useVoiceStore.getState().screenShareConfig).toMatchObject({
      height: 1080, fps: 60, codec: 'auto', customBitrateKbps: null, shareAudio: true, forceSdr: true,
    });
  });
});

describe('Force SDR quality control', () => {
  function desktop() {
    const api: Partial<VeyvoxElectronAPI> = {
      platform: 'win32', getSdrCaptureCapability: vi.fn(async () => ({ supported: true, borderless: true })),
      startSdrCapture: vi.fn(), stopSdrCapture: vi.fn(), configureSdrCapture: vi.fn(), onSdrCaptureEnded: vi.fn(),
    };
    window.veyvox = api as VeyvoxElectronAPI;
    vi.stubGlobal('VideoFrame', class {});
    vi.stubGlobal('MediaStreamTrackGenerator', class {});
  }
  afterEach(() => { delete window.veyvox; vi.unstubAllGlobals(); });

  it('offers a saved, initially-off preference on a capable Windows host', async () => {
    desktop();
    render(<StreamQualityControls />);
    const toggle = await screen.findByRole('switch', { name: 'Force SDR' });
    await waitFor(() => expect(toggle).toBeEnabled());
    expect(toggle).toHaveAttribute('aria-checked', 'false');
    fireEvent.click(toggle);
    expect(useVoiceStore.getState().screenShareConfig.forceSdr).toBe(true);
  });

  it('does not enable Force SDR on an older desktop without the borderless guarantee', async () => {
    desktop();
    vi.mocked(window.veyvox!.getSdrCaptureCapability!).mockResolvedValue({ supported: true } as DesktopSdrCaptureCapability);
    render(<StreamQualityControls />);
    const toggle = await screen.findByRole('switch', { name: 'Force SDR' });
    expect(toggle).toBeDisabled();
    expect(screen.getByText('Requires a compatible Windows desktop app.')).toBeInTheDocument();
  });

  it('shows effective off/unavailable in browsers while preserving a saved Windows preference', async () => {
    delete window.veyvox;
    useVoiceStore.setState({ screenShareConfig: { ...useVoiceStore.getState().screenShareConfig, forceSdr: true } });
    render(<StreamQualityControls />);
    const toggle = await screen.findByRole('switch', { name: 'Force SDR' });
    expect(toggle).toBeDisabled(); expect(toggle).toHaveAttribute('aria-checked', 'false');
    expect(useVoiceStore.getState().screenShareConfig.forceSdr).toBe(true);
  });

  it('keeps a live capture fixed and displays its actual SDR mode rather than a changed preference', async () => {
    desktop();
    useVoiceStore.setState({ isScreenSharing: true, screenShareSdr: true, screenShareConfig: { ...useVoiceStore.getState().screenShareConfig, forceSdr: false } });
    render(<StreamQualityControls />);
    const toggle = await screen.findByRole('switch', { name: 'Force SDR' });
    expect(toggle).toBeDisabled(); expect(toggle).toHaveAttribute('aria-checked', 'true');
    expect(screen.getByText(/Stop sharing and start again/)).toBeInTheDocument();
  });
});

describe('StreamQualityControls System Audio while live', () => {
  function audioSwitch() {
    return screen.getByRole('switch', { name: 'System Audio' });
  }

  it('shows what the share sends, not the preference', () => {
    // Chrome's picker let the user untick audio: the preference is on, the share has none.
    useVoiceStore.setState({
      isScreenSharing: true,
      screenShareAudio: 'unavailable',
      screenShareConfig: { ...useVoiceStore.getState().screenShareConfig, shareAudio: true },
    });
    render(<StreamQualityControls />);
    expect(audioSwitch()).toHaveAttribute('aria-checked', 'false');
  });

  it('is disabled and explains itself where audio cannot be added mid-stream', () => {
    useVoiceStore.setState({ isScreenSharing: true, screenShareAudio: 'unavailable' });
    render(<StreamQualityControls />);
    expect(audioSwitch()).toBeDisabled();
    expect(screen.getByText(/System audio can only be added when a stream starts/)).toBeInTheDocument();
  });

  it('can be turned back on when the capture is held', () => {
    useVoiceStore.setState({ isScreenSharing: true, screenShareAudio: 'held' });
    render(<StreamQualityControls />);
    expect(audioSwitch()).toBeEnabled();
    expect(audioSwitch()).toHaveAttribute('aria-checked', 'false');
    expect(screen.queryByText(/can only be added when a stream starts/)).not.toBeInTheDocument();
  });

  it('can be turned on where the desktop app can add loopback audio', () => {
    useVoiceStore.setState({ isScreenSharing: true, screenShareAudio: 'acquirable' });
    render(<StreamQualityControls />);
    expect(audioSwitch()).toBeEnabled();
  });

  it('reads as on and waits while the audio is being captured', () => {
    useVoiceStore.setState({ isScreenSharing: true, screenShareAudio: 'acquiring' });
    render(<StreamQualityControls />);
    expect(audioSwitch()).toHaveAttribute('aria-checked', 'true');
    expect(audioSwitch()).toBeDisabled();
    expect(screen.getByText('Adding system audio…')).toBeInTheDocument();
  });

  it('can always be turned off while audio is published', () => {
    useVoiceStore.setState({ isScreenSharing: true, screenShareAudio: 'published' });
    render(<StreamQualityControls />);
    expect(audioSwitch()).toHaveAttribute('aria-checked', 'true');
    expect(audioSwitch()).toBeEnabled();
  });
});

describe('the System Audio note in the desktop app', () => {
  // Whether System Audio carries the voice chat to viewers depends on the OS
  // build, which only the desktop app's main process can tell.
  function asDesktop(platform: string, capability?: OwnAudioInSystemAudio) {
    const api: Partial<VeyvoxElectronAPI> = { platform };
    if (capability) api.getSystemAudioCapability = () => Promise.resolve(capability);
    window.veyvox = api as VeyvoxElectronAPI;
  }

  beforeEach(() => { resetSystemAudioCapabilityForTests(); });
  afterEach(() => {
    delete (window as { veyvox?: VeyvoxElectronAPI }).veyvox;
    resetSystemAudioCapabilityForTests();
  });

  it('warns on Windows 10 before System Audio is turned on', async () => {
    asDesktop('win32', 'included');
    render(<StreamQualityControls />);
    expect(await screen.findByText(/viewers will hear their own voices/)).toBeInTheDocument();
    expect(screen.getByRole('switch', { name: 'System Audio' })).toHaveAttribute('aria-checked', 'false');
  });

  it('says the voice chat is left out on Windows 11 once System Audio is on', async () => {
    asDesktop('win32', 'excluded');
    useVoiceStore.setState({ screenShareConfig: { ...useVoiceStore.getState().screenShareConfig, shareAudio: true } });
    render(<StreamQualityControls />);
    expect(await screen.findByText(/but not the voice chat/)).toBeInTheDocument();
  });

  it('keeps the older note with a desktop app that cannot tell', async () => {
    asDesktop('win32');
    useVoiceStore.setState({ screenShareConfig: { ...useVoiceStore.getState().screenShareConfig, shareAudio: true } });
    render(<StreamQualityControls />);
    expect(await screen.findByText(/Windows loopback may capture call audio/)).toBeInTheDocument();
  });
});
