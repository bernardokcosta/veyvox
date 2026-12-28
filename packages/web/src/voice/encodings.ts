import { isVoiceBitrateKbps } from '@veyvox/shared/src/constants';
import type { Outgoing, OutgoingEncoding, OutgoingQuality } from './callMedia';

/** How each kind of sound and picture is encoded. */

/** Clear speech with room for its repairs; what a call without a chosen quality uses. */
export const DEFAULT_VOICE_KBPS = 48;
const SCREEN_AUDIO_BITRATE = 128_000;

/**
 * Lost packets are repaired twice over: the next packet carries a coarse copy (FEC), and
 * there is usually time to ask for the packet itself (NACK). Silence is sent like speech:
 * leaving it out (DTX) saves little and clips the first syllable after a pause.
 */
const SOUND = { opusFec: true, opusNack: true, opusDtx: false } as const;

/** @param kbps the quality of the voice channel; anything else than one of its choices means the default. */
export function microphoneQuality(kbps: number | null | undefined): OutgoingQuality & { encodings: [OutgoingEncoding] } {
  return { encodings: [{ maxBitrate: (isVoiceBitrateKbps(kbps) ? kbps : DEFAULT_VOICE_KBPS) * 1000 }] };
}

export function microphoneOutgoing(track: MediaStreamTrack, kbps: number | null | undefined): Outgoing {
  const { encodings } = microphoneQuality(kbps);
  return {
    track,
    encodings,
    sizes: [],
    codecOptions: { ...SOUND, opusStereo: false, opusMaxAverageBitrate: encodings[0].maxBitrate },
  };
}

export function screenAudioOutgoing(track: MediaStreamTrack): Outgoing {
  return {
    track,
    encodings: [{ maxBitrate: SCREEN_AUDIO_BITRATE }],
    sizes: [],
    codecOptions: { ...SOUND, opusStereo: true, opusMaxAverageBitrate: SCREEN_AUDIO_BITRATE },
  };
}

export interface PictureQuality {
  maxBitrate: number;
  maxFramerate: number;
}

/** What a smaller copy of a camera may cost, by its longer side. */
const CAMERA_COPY_BITRATES = [[320, 160_000], [480, 300_000], [640, 600_000], [960, 1_200_000]] as const;
/** A picture this small is not worth another copy. */
const SMALLEST_FULL_SIDE = 480;
const TWO_COPIES_FROM_SIDE = 960;
/** The smallest copy is for tiles in a corner. */
const SMALL_COPY_FRAMERATE = 20;
/** What a camera sends until it has told its size. */
const ASSUMED_SIDE = 1280;

/**
 * A camera in up to three sizes, so that everybody gets the one they draw, and a weak
 * connection gets a smaller one instead of a frozen one. Always VP8: every browser
 * encodes several sizes of it, without depending on what a video chip accepts.
 */
export function cameraEncodings(
  { width, height }: Pick<MediaTrackSettings, 'width' | 'height'>,
  { maxBitrate, maxFramerate }: PictureQuality,
): Pick<Outgoing, 'encodings' | 'sizes'> {
  const side = Math.max(width ?? 0, height ?? 0) || ASSUMED_SIDE;
  const scales = side >= TWO_COPIES_FROM_SIDE ? [4, 2] : side > SMALLEST_FULL_SIDE ? [2] : [];
  const copies = scales.map((scaleResolutionDownBy) => {
    const size = Math.round(side / scaleResolutionDownBy);
    const [, bitrate] = CAMERA_COPY_BITRATES.find(([largest]) => size <= largest) ?? CAMERA_COPY_BITRATES.at(-1)!;
    return {
      size,
      encoding: {
        scaleResolutionDownBy,
        // The person or the server may have set the full picture very low.
        maxBitrate: Math.round(Math.min(bitrate, maxBitrate / scaleResolutionDownBy)),
        maxFramerate: scaleResolutionDownBy === 4 ? Math.min(maxFramerate, SMALL_COPY_FRAMERATE) : maxFramerate,
      },
    };
  });
  return {
    encodings: [...copies.map(({ encoding }) => encoding), { scaleResolutionDownBy: 1, maxBitrate, maxFramerate }],
    sizes: [...copies.map(({ size }) => size), side],
  };
}
