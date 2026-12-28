import { describe, it, expect, beforeEach, vi } from 'vitest';

// Stub heavy / side-effectful imports pulled in transitively by utils/voice.
vi.mock('../audio/AudioManager', () => ({
  AudioManager: { getInstance: () => ({}) },
}));
vi.mock('../hooks/useWebSocket', () => ({
  wsSend: vi.fn(),
}));
vi.mock('./voice', () => ({
  broadcastVoiceStatus: vi.fn(),
}));
vi.mock('./screenShare', () => ({
  stopScreenShare: vi.fn(async () => {}),
}));

import { handleScreenShareAction } from './voiceActions';
import { stopScreenShare } from './screenShare';
import { broadcastVoiceStatus } from './voice';
import type { CallMedia } from '../voice/callMedia';
import { setCallMedia } from '../voice/currentCall';
import { useVoiceStore } from '../stores/voiceStore';
import { useScreenShareSetupStore } from '../stores/screenShareSetupStore';

const media = {} as CallMedia;

describe('handleScreenShareAction', () => {
  beforeEach(() => {
    vi.clearAllMocks();
    setCallMedia(media);
    useVoiceStore.setState({ isScreenSharing: false });
    useScreenShareSetupStore.setState({ isOpen: false });
  });

  it('opens the setup screen instead of capturing when idle', async () => {
    await handleScreenShareAction();
    expect(useScreenShareSetupStore.getState().isOpen).toBe(true);
    expect(stopScreenShare).not.toHaveBeenCalled();
    expect(broadcastVoiceStatus).not.toHaveBeenCalled();
  });

  it('delegates the stop when live, leaving the broadcast to stopScreenShare', async () => {
    useVoiceStore.setState({ isScreenSharing: true });
    await handleScreenShareAction();
    expect(stopScreenShare).toHaveBeenCalledWith(media);
    expect(useScreenShareSetupStore.getState().isOpen).toBe(false);
    // stopScreenShare owns the voice_status broadcast so that every stop path
    // gets it, not just this one; see screenShare.test.ts.
    expect(broadcastVoiceStatus).not.toHaveBeenCalled();
  });

  it('does nothing without a call', async () => {
    setCallMedia(null);
    await handleScreenShareAction();
    expect(useScreenShareSetupStore.getState().isOpen).toBe(false);
    expect(stopScreenShare).not.toHaveBeenCalled();
  });
});
