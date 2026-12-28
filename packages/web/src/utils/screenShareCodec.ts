import type { OutgoingCodec } from '../voice/callMedia';
import { isAndroidWebView } from '../platform/androidScreenShare';

export type ScreenShareCodec = 'vp9' | 'h264';
export type ScreenShareCodecPreference = ScreenShareCodec | 'auto';
export const AUTO_SCREEN_SHARE_QUALITY = { height: 1080, fps: 60, customBitrateKbps: null, codec: 'auto' } as const;

/** H.265 was a choice once. Most viewers cannot play it, so it means "whatever works best" now. */
export function normalizeScreenShareCodec(value: unknown): ScreenShareCodecPreference {
  if (value === 'h265') {
    return 'auto';
  }
  return value === 'auto' || value === 'h264' ? value : 'vp9';
}

function canSend(codec: OutgoingCodec): boolean {
  if (typeof RTCRtpSender === 'undefined' || typeof RTCRtpSender.getCapabilities !== 'function') {
    return true;
  }
  const codecs = RTCRtpSender.getCapabilities('video')?.codecs;
  return !codecs || codecs.some(({ mimeType }) => mimeType.toLowerCase() === `video/${codec}`);
}

/**
 * The codec a share goes out with. The saved choice stays as it is, for another device.
 *
 * H.264 is the one that video chips encode, which leaves the processor to the game being
 * shared. The Android app always sends VP8: its WebView has no H.264 of its own, and the
 * phone's may refuse the odd sizes of a phone screen. Firefox encodes H.264 only in
 * software and in a low profile, where VP8 looks better.
 */
export function resolveScreenShareCodec(preference: ScreenShareCodecPreference): OutgoingCodec {
  if (isAndroidWebView()) {
    return 'vp8';
  }
  const wanted = preference !== 'auto' ? preference : /\bFirefox\//.test(navigator.userAgent) ? 'vp8' : 'h264';
  return canSend(wanted) ? wanted : 'vp8';
}
