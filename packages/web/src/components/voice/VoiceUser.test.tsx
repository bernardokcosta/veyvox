import { beforeEach, describe, expect, it, vi } from 'vitest';
import { render } from '@testing-library/react';
import { VoiceUser } from './VoiceUser';
import { useVoiceStore } from '../../stores/voiceStore';
import { useSpaceStore } from '../../stores/spaceStore';
import { testParticipant } from '../../voice/testing';
import type { UserTile } from '../../utils/gridTiles';

vi.mock('../../audio/AudioManager', () => ({
  AudioManager: { getInstance: () => ({}) },
}));

function remoteCameraTile(): UserTile {
  const videoTrack = {
    addEventListener: () => {},
    removeEventListener: () => {},
    readyState: 'live',
  } as unknown as MediaStreamTrack;
  const participant = testParticipant('bob', { isCameraOn: true, videoTrack });
  return {
    kind: 'user',
    key: participant.identity,
    participant,
    videoTrack,
    audioTrack: null,
  };
}

beforeEach(() => {
  useVoiceStore.setState({
    isDeafened: false,
    currentVoiceChannelId: 'voice-1',
    speakingParticipantIds: new Set(),
    spaceMutedUserIds: new Set(),
    spaceDeafenedUserIds: new Set(),
    permissionMutedUserIds: new Set(),
    unwatchedCameras: new Set(),
    participantMutes: new Map(),
  });
  useSpaceStore.setState({
    channelToSpaceMap: new Map([['voice-1', 'space-1']]),
    members: [],
  });
});

describe('VoiceUser camera tile', () => {
  it('keeps remote camera video muted so it never registers an OS media session for this app', () => {
    const { container } = render(<VoiceUser tile={remoteCameraTile()} />);
    const video = container.querySelector('video');
    expect(video).not.toBeNull();
    expect(video!.muted).toBe(true);
  });
});
