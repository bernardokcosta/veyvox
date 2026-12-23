import { Track, type LocalAudioTrack, type Room } from 'livekit-client';
import { AudioManager } from '../audio/AudioManager';
import { useVoiceStore } from '../stores/voiceStore';
import { isMicEffectivelyMuted } from './voiceActions';

/**
 * The one place that puts the microphone on the air.
 *
 * Publishing is asynchronous, and the user can mute, be muted by a moderator
 * or lose the device at any await in it. The rule kept here is that no
 * microphone is audible to the room while `isMicEffectivelyMuted()`.
 */

/** Publishes of each room run one after another, so a room never gets two microphones. */
const _publishes = new WeakMap<Room, Promise<void>>();

function findMicPublication(room: Room) {
  return room.localParticipant.getTrackPublications().find((pub) => pub.source === Track.Source.Microphone);
}

/**
 * Ensures a fresh microphone track from the AudioManager pipeline is published
 * to the supplied room. If the existing publication is already current (live
 * MediaStreamTrack matching the latest AudioManager streamGeneration), this is
 * a no-op apart from un-muting. Otherwise the stale track is unpublished and a
 * cloned destination-node track is published in its place.
 *
 * While muted nothing is published or unmuted. `lastMicGenRef` then keeps the
 * generation of the track still published, so the next unmute replaces it.
 *
 * Called from the syncMic effect and from the input-track-loss recovery path,
 * which cannot rely on the effect's deps: losing a device re-renders nothing.
 */
export function republishMicrophone(
  room: Room,
  lastMicGenRef: { current: number },
  isCurrentRoom: () => boolean,
): Promise<void> {
  const previous = _publishes.get(room) ?? Promise.resolve();
  const run = previous.catch(() => {}).then(() => publishCurrentMicrophone(room, lastMicGenRef, isCurrentRoom));
  _publishes.set(room, run);
  return run;
}

async function publishCurrentMicrophone(
  room: Room,
  lastMicGenRef: { current: number },
  isCurrentRoom: () => boolean,
): Promise<void> {
  const mustNotPublish = () => !isCurrentRoom() || isMicEffectivelyMuted();
  if (mustNotPublish()) return;

  const audioManager = AudioManager.getInstance();
  const currentGen = audioManager.getStreamGeneration();
  const micPub = findMicPublication(room);

  if (micPub?.track) {
    // Track already published — check if it's still current
    if (micPub.track.mediaStreamTrack?.readyState === 'live' && lastMicGenRef.current === currentGen) {
      // Current and live — just unmute if needed
      if (micPub.isMuted) {
        await room.localParticipant.setMicrophoneEnabled(true);
        if (isMicEffectivelyMuted()) await room.localParticipant.setMicrophoneEnabled(false);
      }
      return;
    }
    // Track is stale (device or constraint change) — replace it
    await room.localParticipant.unpublishTrack(micPub.track as LocalAudioTrack);
    if (mustNotPublish()) return;
  }

  // Publish fresh track from AudioManager pipeline
  const audioTrack = audioManager.getFreshTrack();
  if (!audioTrack) return;

  console.log('[LiveKit] Publishing fresh microphone track (gen:', currentGen, ')');
  // The sender can carry audio before the SDK reports the publication, and
  // until then there is nothing to mute: the raw track follows the mute state.
  const followMute = () => { audioTrack.enabled = !isMicEffectivelyMuted(); };
  const unfollow = useVoiceStore.subscribe(followMute);
  try {
    await room.localParticipant.publishTrack(audioTrack, {
      name: 'microphone',
      source: Track.Source.Microphone,
    });
  } finally {
    unfollow();
  }
  lastMicGenRef.current = currentGen;
  // The SDK published it as unmuted whatever happened meanwhile.
  if (isMicEffectivelyMuted()) await room.localParticipant.setMicrophoneEnabled(false);
  else followMute();
}

/**
 * Mute the published microphone while the room is reconnecting. Media can
 * still flow then, and `setMicrophoneEnabled` would wait for a republish, so
 * the track itself is muted; the SDK keeps that across either kind of
 * reconnect.
 */
export async function silenceWhileReconnecting(room: Room): Promise<void> {
  const micPub = findMicPublication(room);
  if (micPub?.track && !micPub.isMuted) await (micPub.track as LocalAudioTrack).mute();
}
