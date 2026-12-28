import type { ParticipantInfo } from '../voice/participants';
import { NOTHING_HIDDEN, type OwnViewHidden } from './ownView';

export interface UserTile {
  kind: 'user';
  key: string;                        // participant.identity
  participant: ParticipantInfo;
  videoTrack: MediaStreamTrack | null; // camera only
  audioTrack: MediaStreamTrack | null; // mic
}

export interface StreamTile {
  kind: 'stream';
  key: string;                        // `${identity}:stream`
  participant: ParticipantInfo;
  screenTrack: MediaStreamTrack | null;
  screenAudioTrack: MediaStreamTrack | null;
  /**
   * The participant has no tile of their own: the stream tile stands for
   * them and carries their voice state (speaking ring, mute/deafen badges,
   * participant context menu). True while sharing with the camera off.
   */
  representsParticipant: boolean;
}

export type GridTile = UserTile | StreamTile;

/**
 * One tile per participant, plus one per screen share. A participant who
 * shares with the camera off gets a single tile: their stream tile takes the
 * place of their own (`representsParticipant`). With the camera on they get
 * both, camera then stream. The camera test is `isCameraOn`, not a live
 * video track, so the count does not flap while a camera subscribes, and a
 * camera the viewer chose not to watch keeps its tile (and with it the
 * "Watch camera" menu item).
 *
 * `hidden` leaves out the user's own tiles they hid. With their share hidden
 * they get their own tile back, and with their own tile hidden the share is a
 * plain stream tile that stands for nobody.
 */
export function deriveGridTiles(participants: ParticipantInfo[], hidden: OwnViewHidden = NOTHING_HIDDEN): GridTile[] {
  const tiles: GridTile[] = [];
  for (const p of participants) {
    const showsParticipant = !(p.isLocal && hidden.tile);
    const showsStream = p.isScreenSharing && !(p.isLocal && hidden.screen);
    const streamStandsForParticipant = showsParticipant && showsStream && !p.isCameraOn;
    if (showsParticipant && !streamStandsForParticipant) {
      const hasLiveVideo = p.isCameraOn && p.videoTrack?.readyState === 'live';
      tiles.push({
        kind: 'user',
        key: p.identity,
        participant: p,
        videoTrack: hasLiveVideo ? p.videoTrack : null,
        audioTrack: p.audioTrack,
      });
    }
    if (showsStream) {
      tiles.push({
        kind: 'stream',
        key: `${p.identity}:stream`,
        participant: p,
        screenTrack: p.screenTrack,
        screenAudioTrack: p.screenAudioTrack,
        representsParticipant: streamStandsForParticipant,
      });
    }
  }
  return tiles;
}

/**
 * The tile `focusedId` designates. A participant's own key also resolves to
 * the stream tile that stands for them, so a focused participant who starts
 * sharing with the camera off stays focused.
 */
export function findFocusedTile<T extends GridTile | { kind: 'game-room' | 'game-stage'; key: string }>(
  tiles: readonly T[],
  focusedId: string | null,
): T | null {
  if (!focusedId) return null;
  return tiles.find((t) => t.key === focusedId)
    ?? tiles.find((t) => t.kind === 'stream' && t.representsParticipant && t.participant.identity === focusedId)
    ?? null;
}
