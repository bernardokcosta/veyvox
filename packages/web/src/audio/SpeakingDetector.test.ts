import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { ParticipantInfo } from '../voice/participants';
const audio = vi.hoisted(() => ({
  sample: 140,
  /** What the voice gate reports; null while its worklet is unavailable. */
  gate: null as { levelDb: number; active: boolean } | null,
}));
vi.mock('./AudioManager', () => ({ AudioManager: { getInstance: () => ({
  getVoiceLevel: () => audio.gate,
  getAnalyserNode: () => ({ fftSize: 256, getFloatTimeDomainData: (buffer: Float32Array) => buffer.fill((audio.sample - 128) / 128) }),
}) } }));
import { SpeakingDetector } from './SpeakingDetector';
import { useAuthStore } from '../stores/authStore';
import { useSpaceStore } from '../stores/spaceStore';
import { useVoiceStore } from '../stores/voiceStore';
import type { User } from '@veyvox/shared';
const identity = 'me:exact@retained.invalid';
beforeEach(() => {
  vi.useFakeTimers(); audio.sample = 140; audio.gate = null;
  useAuthStore.setState({ user: { id: 'me' } as User });
  useSpaceStore.setState({ channelToSpaceMap: new Map([['voice', 'space']]) });
  useVoiceStore.setState({ ...useVoiceStore.getInitialState(), currentVoiceChannelId: 'voice' });
  SpeakingDetector.getInstance().syncTracks([{ identity, userId: 'me', isLocal: true } as ParticipantInfo]);
});
afterEach(() => { SpeakingDetector.getInstance().clear(); vi.useRealTimers(); });
describe('native local speaking detection', () => {
  it('honors native moderator mute and deafen without a peer identity lookup', () => {
    vi.advanceTimersByTime(50); expect(useVoiceStore.getState().speakingParticipantIds.has(identity)).toBe(true);
    useVoiceStore.setState({ spaceMutedUserIds: new Set(['space:me']) }); vi.advanceTimersByTime(50);
    expect(useVoiceStore.getState().speakingParticipantIds.size).toBe(0);
    useVoiceStore.setState({ spaceMutedUserIds: new Set(), spaceDeafenedUserIds: new Set(['space:me']) }); vi.advanceTimersByTime(50);
    expect(useVoiceStore.getState().speakingParticipantIds.size).toBe(0);
    useVoiceStore.setState({ spaceDeafenedUserIds: new Set() }); vi.advanceTimersByTime(50);
    expect(useVoiceStore.getState().speakingParticipantIds.has(identity)).toBe(true);
  });
  it('keeps five silent hold frames and releases its polling timer on clear', () => {
    vi.advanceTimersByTime(50); audio.sample = 128; vi.advanceTimersByTime(250);
    expect(useVoiceStore.getState().speakingParticipantIds.has(identity)).toBe(true); vi.advanceTimersByTime(50);
    expect(useVoiceStore.getState().speakingParticipantIds.size).toBe(0); SpeakingDetector.getInstance().clear(); expect(vi.getTimerCount()).toBe(0);
  });

  it('follows the voice gate while its worklet runs, whatever the analyser reads', () => {
    audio.gate = { levelDb: -60, active: false };
    vi.advanceTimersByTime(50);
    expect(useVoiceStore.getState().speakingParticipantIds.has(identity)).toBe(false);
    audio.sample = 128; audio.gate = { levelDb: -45, active: true };
    vi.advanceTimersByTime(50);
    expect(useVoiceStore.getState().speakingParticipantIds.has(identity)).toBe(true);
    audio.gate = { levelDb: -60, active: false };
    vi.advanceTimersByTime(50);
    expect(useVoiceStore.getState().speakingParticipantIds.has(identity)).toBe(false);
  });

  it('clears the speaking hold immediately when the microphone is permission-muted', () => {
    vi.advanceTimersByTime(50);
    expect(useVoiceStore.getState().speakingParticipantIds.has(identity)).toBe(true);
    useVoiceStore.getState().setPermissionMutedUser('space', 'me', true);
    vi.advanceTimersByTime(50);
    expect(useVoiceStore.getState().speakingParticipantIds.has(identity)).toBe(false);
    audio.sample = 128;
    useVoiceStore.getState().setPermissionMutedUser('space', 'me', false);
    vi.advanceTimersByTime(50);
    expect(useVoiceStore.getState().speakingParticipantIds.has(identity)).toBe(false);
  });
});
