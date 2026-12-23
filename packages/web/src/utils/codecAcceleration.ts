/** Whether a codec runs on the video engine, in software, or cannot be told. */
export type CodecAcceleration = 'hardware' | 'software' | 'unknown';

/** Codec libraries WebRTC runs on the CPU, by the names its stats use for them. */
const SOFTWARE_CODECS = /openh264|libvpx|libaom|ffmpeg|dav1d/i;

/**
 * With two layers Chromium names one encoder per layer, lowest first:
 * `SimulcastEncoderAdapter (OpenH264, MediaFoundation...)`. The full layer is
 * the one that costs, so it speaks for the share.
 */
export function fullLayerImplementation(implementation: string): string {
  const layers = /^SimulcastEncoderAdapter \((.*)\)$/.exec(implementation)?.[1];
  return layers ? layers.split(', ').at(-1)! : implementation;
}

/**
 * The browser's own flag covers all layers together, so a software full layer
 * beside a hardware light copy would read as hardware: a known library name
 * wins. Without a flag or a known name the answer is `unknown`, never a guess.
 */
export function codecAcceleration(implementation: string | null, powerEfficient: boolean | null): CodecAcceleration {
  if (implementation && SOFTWARE_CODECS.test(fullLayerImplementation(implementation))) return 'software';
  if (powerEfficient === null) return 'unknown';
  return powerEfficient ? 'hardware' : 'software';
}
