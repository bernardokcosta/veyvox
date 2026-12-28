import { MAX_SOUNDBOARD_BYTES, SOUNDBOARD_SAMPLE_RATE } from '@veyvox/shared/src/soundboard';

/** How long a sound is, or `null` when it is not the WAV the server takes. */
export function soundboardWavDuration(bytes: Uint8Array): number | null {
  if (bytes.length < 46 || bytes.length > MAX_SOUNDBOARD_BYTES) return null;
  const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  const tag = (offset: number, value: string) => [...value].every((c, i) => bytes[offset + i] === c.charCodeAt(0));
  if (!tag(0, 'RIFF') || !tag(8, 'WAVE') || !tag(12, 'fmt ') || !tag(36, 'data')
    || view.getUint32(4, true) !== bytes.length - 8 || view.getUint32(16, true) !== 16
    || view.getUint16(20, true) !== 1 || view.getUint16(22, true) !== 1
    || view.getUint32(24, true) !== SOUNDBOARD_SAMPLE_RATE
    || view.getUint32(28, true) !== SOUNDBOARD_SAMPLE_RATE * 2
    || view.getUint16(32, true) !== 2 || view.getUint16(34, true) !== 16
    || view.getUint32(40, true) !== bytes.length - 44 || (bytes.length - 44) % 2 !== 0) return null;
  return (bytes.length - 44) / (SOUNDBOARD_SAMPLE_RATE * 2);
}
