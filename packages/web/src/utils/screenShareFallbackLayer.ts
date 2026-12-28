import type { OutgoingCodec } from '../voice/callMedia';
import { isAndroidWebView } from '../platform/androidScreenShare';

/**
 * The second, lighter copy of a screen share.
 *
 * With a single layer the server has nothing smaller to give a viewer whose
 * connection cannot carry the full stream: the picture freezes. With this
 * layer it switches that one viewer down and back up, and nobody else
 * notices. It shares the full layer's codec and RTP sender.
 */
export interface ScreenShareFallbackLayer {
  scaleResolutionDownBy: number;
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
 * Whether this client can encode the second layer. A VP9 share has a single
 * size whose frame rate the server can lower for one viewer. Outside desktop
 * Chromium the share keeps its single layer: Android's MediaProjection path
 * and the other engines are not known to encode a screen twice reliably.
 */
export function supportsScreenShareFallbackLayer(codec: OutgoingCodec, userAgent = navigator.userAgent): boolean {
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
    maxBitrate: Math.round(Math.max(MIN_BITRATE, Math.min(proportional, MAX_BITRATE, full.maxBitrate * MAX_BITRATE_SHARE))),
    maxFramerate,
  };
}
