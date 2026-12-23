import { Track, VideoQuality, type RemoteTrackPublication, type Room } from 'livekit-client';
import { useVoiceStore } from '../stores/voiceStore';
import { parseIdentity } from './liveKitIdentity';
import { receivesCamera } from './receiveVideoMode';

/**
 * Which remote tracks this client receives. The room joins with
 * `autoSubscribe: false`, so nothing arrives that is not asked for here.
 */
function isWanted(source: Track.Source, userId: string): boolean {
  const state = useVoiceStore.getState();
  switch (source) {
    case Track.Source.Camera: return receivesCamera(state, userId);
    case Track.Source.ScreenShare: return state.receiveVideoMode !== 'audio' && state.watchingStreams.has(userId);
    case Track.Source.ScreenShareAudio: return state.watchingStreams.has(userId);
    default: return true;
  }
}

/** Ask for a publication if the user wants it, in the quality they chose. */
export function subscribeIfWanted(publication: RemoteTrackPublication, identity: string): void {
  if (!isWanted(publication.source, parseIdentity(identity).userId)) return;
  publication.setSubscribed(true);
  if (publication.source !== Track.Source.Camera) return;
  // Set after subscribing: the SDK ignores a quality for a track that is not wanted.
  const quality = useVoiceStore.getState().receiveVideoMode === 'saver' ? VideoQuality.LOW : VideoQuality.HIGH;
  if (publication.videoQuality !== quality) publication.setVideoQuality(quality);
}

/** Bring every subscription of the room in line with what the user wants. For a changed mode. */
export function applyReceivePolicy(room: Room): void {
  room.remoteParticipants.forEach((participant) => {
    participant.trackPublications.forEach((pub) => {
      const publication = pub as RemoteTrackPublication;
      if (isWanted(publication.source, parseIdentity(participant.identity).userId)) subscribeIfWanted(publication, participant.identity);
      else publication.setSubscribed(false);
    });
  });
}
