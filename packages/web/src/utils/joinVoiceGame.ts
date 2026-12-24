import type { VoiceGame } from '@veyvox/shared';
import { useGameStore } from '../stores/gameStore';
import { useSpaceStore } from '../stores/spaceStore';
import { useUIStore } from '../stores/uiStore';
import { useVoiceStore } from '../stores/voiceStore';
import { joinVoiceChannel } from './voice';

/** Whether this client is in that exact game room. */
export function isInVoiceGame(channelId: string, game: VoiceGame): boolean {
  const { joinedRoom, target } = useGameStore.getState();
  return target?.channelId === channelId
    && joinedRoom?.gameId === game.gameId && joinedRoom.roomId === game.roomId;
}

/**
 * One-click way into the game room someone is in, from outside the voice grid
 * (their profile): joins their voice channel when needed, opens it on the game
 * and enters the room. Returns to the room when this client is already in it.
 * `joinVoiceChannel` is always delegated to, as in `watchUserScreen`: it does
 * nothing when already live in the channel and reconnects a dropped session.
 */
export function joinVoiceGame(channelId: string, game: VoiceGame, navigate: (path: string) => void): void {
  const games = useGameStore.getState();
  const voice = useVoiceStore.getState();
  if (isInVoiceGame(channelId, game)) {
    games.setFocused(true);
  } else {
    // Before the join: it binds the game store to the channel, which picks this up.
    games.requestRoom({ channelId, gameId: game.gameId, roomId: game.roomId });
  }
  joinVoiceChannel(channelId, voice.connectFn ?? undefined);
  voice.setFocusedParticipant(null);

  const ui = useUIStore.getState();
  if (ui.isMobile) {
    if (ui.mobileStack.at(-1)?.screen !== 'voice-full') ui.pushMobileScreen('voice-full');
    return;
  }
  const spaceId = useSpaceStore.getState().channelToSpaceMap.get(channelId);
  if (spaceId) navigate(`/channels/${spaceId}/${channelId}`);
}
