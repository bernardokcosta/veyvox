import { beforeEach, describe, expect, it, vi } from 'vitest';

vi.mock('../audio/AudioManager', () => ({
  AudioManager: {
    getInstance: vi.fn().mockReturnValue({
      setInputVolume: vi.fn(),
      setOutputDevice: vi.fn(),
      setVolume: vi.fn(),
      playSound: vi.fn(),
      clearInputDenial: vi.fn(),
      resumeContext: vi.fn().mockResolvedValue(undefined),
      setInputDevice: vi.fn().mockResolvedValue(undefined),
      ensureContext: vi.fn().mockResolvedValue(undefined),
      getProcessedMicStream: vi.fn().mockResolvedValue({}),
    }),
  },
}));

vi.mock('../hooks/useWebSocket', () => ({
  wsSend: vi.fn(),
}));

import { useAuthStore } from '../stores/authStore';
import { useSpaceStore } from '../stores/spaceStore';
import { useVoiceStore } from '../stores/voiceStore';
import { testUser } from '../test/userFixtures';
import { joinVoiceChannel } from './voice';
import { getSpaceEnforcementState, handleMuteAction } from './voiceActions';

describe('AFK channel mute enforcement & unmute after leaving AFK', () => {
  const spaceId = 'sp-1';
  const afkChannelId = 'ch-afk';
  const normalChannelId = 'ch-normal';

  beforeEach(() => {
    vi.clearAllMocks();
    useAuthStore.setState({ user: testUser('me') });
    useSpaceStore.setState({
      spaces: [{ id: spaceId, name: 'Test', afkChannelId, afkTimeoutSeconds: 300 } as never],
      channelToSpaceMap: new Map([
        [afkChannelId, spaceId],
        [normalChannelId, spaceId],
      ]),
    });
    useVoiceStore.getState().reset();
    useVoiceStore.setState({ isMuted: false, isDeafened: false });
  });

  it('keeps the user unable to unmute inside AFK, then allows unmuting after switching to a normal channel', () => {
    // Join AFK and receive server voice_permission_muted { muted: true }
    joinVoiceChannel(afkChannelId);
    useVoiceStore.getState().setPermissionMutedUser(spaceId, 'me', true);

    expect(getSpaceEnforcementState().isSpaceMuted).toBe(true);
    useVoiceStore.setState({ isMuted: true });
    handleMuteAction(false, false);
    // Must stay muted while in AFK
    expect(useVoiceStore.getState().isMuted).toBe(true);

    // Switch to a normal voice channel
    joinVoiceChannel(normalChannelId);

    expect(useVoiceStore.getState().permissionMutedUserIds.has(`${spaceId}:me`)).toBe(false);
    expect(getSpaceEnforcementState().isSpaceMuted).toBe(false);

    // User can now unmute themselves
    handleMuteAction(false, false);
    expect(useVoiceStore.getState().isMuted).toBe(false);
  });

  it('clears stale permissionMutedUserIds on leaveVoice', () => {
    joinVoiceChannel(afkChannelId);
    useVoiceStore.getState().setPermissionMutedUser(spaceId, 'me', true);
    expect(useVoiceStore.getState().permissionMutedUserIds.has(`${spaceId}:me`)).toBe(true);

    useVoiceStore.getState().leaveVoice();
    expect(useVoiceStore.getState().permissionMutedUserIds.has(`${spaceId}:me`)).toBe(false);
  });
});
