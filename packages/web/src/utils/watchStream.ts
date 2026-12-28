import { AudioManager } from '../audio/AudioManager';
import { useSpaceStore } from '../stores/spaceStore';
import { useVoiceStore } from '../stores/voiceStore';
import { getSfxVolume } from './sfx';
import { joinVoiceChannel } from './voice';

/**
 * Watches somebody's screen share in `channelId`. The watch is bound to that channel:
 * outside of it nothing is asked for, and in it the share arrives as soon as it is there
 * (`voice/watchList.ts`). Focuses the stream tile when its video is already live;
 * focusing earlier would be cleared by the grid before the first frame.
 */
export function subscribeUserScreen(sharerUserId: string, channelId: string): void {
  const vs = useVoiceStore.getState();
  vs.watchStream(sharerUserId, channelId);
  if (vs.currentVoiceChannelId !== channelId) return;
  const participant = vs.participants.find((p) => p.userId === sharerUserId);
  if (participant?.screenTrack?.readyState === 'live') {
    vs.setFocusedParticipant(`${participant.identity}:stream`);
  }
}

/**
 * One-click watch from outside the voice grid (profile popout): viewer
 * feedback now, join + navigate when needed, then watch. `joinVoiceChannel`
 * is always delegated to: it no-ops when already live in the channel but
 * reconnects a dropped session (same channel, disconnected).
 */
export function watchUserScreen(channelId: string, sharerUserId: string, navigate: (path: string) => void): void {
  AudioManager.getInstance().playSound('stream_user_joined', { volume: getSfxVolume() });
  const vs = useVoiceStore.getState();
  joinVoiceChannel(channelId, vs.connectFn ?? undefined);
  const spaceId = useSpaceStore.getState().channelToSpaceMap.get(channelId);
  if (spaceId) navigate(`/channels/${spaceId}/${channelId}`);
  subscribeUserScreen(sharerUserId, channelId);
}

/** Stops watching a sharer's screen in `channelId`, and gives up the focus on it. */
export function stopWatchingUserScreen(sharerUserId: string, channelId: string): void {
  const vs = useVoiceStore.getState();
  vs.unwatchStream(sharerUserId);
  const participant = vs.currentVoiceChannelId === channelId
    ? vs.participants.find((p) => p.userId === sharerUserId) : undefined;
  if (participant && vs.focusedParticipantId === `${participant.identity}:stream`) {
    vs.setFocusedParticipant(null);
  }
  AudioManager.getInstance().playSound('stream_user_left', { volume: getSfxVolume() });
}
