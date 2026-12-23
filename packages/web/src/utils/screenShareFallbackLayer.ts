import { VideoPreset } from 'livekit-client';
import type { VideoCodec } from 'livekit-client';
import { isAndroidWebView } from '../platform/androidScreenShare';

/**
 * The second, lighter copy of a screen share.
 *
 * With a single layer the SFU has nothing smaller to give a viewer whose
 * connection cannot carry the full stream: it keeps sending all of it, the
 * link fills up, the picture freezes and the voices on the same link break up
 * with it. With this layer it switches that one viewer down and back up, and
 * nobody else notices. It shares the full layer's codec and RTP sender.
 */
export interface ScreenShareFallbackLayer {
  scaleResolutionDownBy: number;
  width: number;
  height: number;
  maxBitrate: number;
  maxFramerate: number;
}

/** Short side of the lighter copy; smaller sources use half of theirs instead. */
const MAX_SHORT_SIDE = 540;
/** Below this short side the full layer is already light enough on its own. */
const MIN_SOURCE_SHORT_SIDE = 540;
const MAX_FRAMERATE = 30;
const MIN_BITRATE = 300_000;
const MAX_BITRATE = 1_500_000;
/** Smaller pictures need more bits per pixel to stay legible. */
const BITS_PER_PIXEL_BOOST = 1.4;
/** What the lighter copy may cost next to the full one, on the sharer's upload. */
const MAX_BITRATE_SHARE = 0.25;

/**
 * Whether this client can encode the second layer. The SDK publishes a VP9 or
 * AV1 screen share as `L1T3`: the SFU can drop its frame rate for one viewer,
 * but there is no smaller picture to switch to. An HEVC share falls back by
 * codec instead (docs/systems/voice.md). Outside desktop Chromium the share keeps
 * its single layer: Android's MediaProjection path and the other engines are
 * not known to encode a screen twice reliably.
 */
export function supportsScreenShareFallbackLayer(codec: VideoCodec, userAgent = navigator.userAgent): boolean {
  if (codec !== 'h264' && codec !== 'vp8') return false;
  if (isAndroidWebView()) return false;
  return /\bChrome\/\d/.test(userAgent) && !/Android|Mobile/.test(userAgent);
}

export function computeScreenShareFallbackLayer(
  source: { width?: number; height?: number },
  full: { maxBitrate: number; maxFramerate: number },
): ScreenShareFallbackLayer | null {
  const { width, height } = source;
  if (!width || !height) return null;
  const shortSide = Math.min(width, height);
  if (shortSide < MIN_SOURCE_SHORT_SIDE) return null;
  const scale = Math.max(2, shortSide / MAX_SHORT_SIDE);
  const maxFramerate = Math.min(full.maxFramerate, MAX_FRAMERATE);
  const proportional = full.maxBitrate / (scale * scale) * (maxFramerate / full.maxFramerate) * BITS_PER_PIXEL_BOOST;
  return {
    scaleResolutionDownBy: scale,
    width: Math.round(width / scale),
    height: Math.round(height / scale),
    maxBitrate: Math.round(Math.max(MIN_BITRATE, Math.min(proportional, MAX_BITRATE, full.maxBitrate * MAX_BITRATE_SHARE))),
    maxFramerate,
  };
}

/** The layer in the form `publishTrack` takes. */
export function toSimulcastPreset(layer: ScreenShareFallbackLayer, priority: RTCPriorityType): VideoPreset {
  return new VideoPreset(layer.width, layer.height, layer.maxBitrate, layer.maxFramerate, priority);
}
