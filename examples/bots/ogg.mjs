// Reads the Opus packets out of an Ogg Opus file (.opus, .ogg), the way they go
// into `bot_voice_sound`. No dependencies. Any sound becomes such a file with
//
//   ffmpeg -i song.mp3 -c:a libopus -b:a 96k -frame_duration 20 song.opus

const HEADER_BYTES = 27;
/** A segment shorter than this ends a packet (RFC 3533). */
const FULL_SEGMENT = 255;
/** Samples of one frame, at 48 kHz, by the first five bits of a packet (RFC 6716, 3.1). */
const LOW_RATE_FRAMES = [480, 960, 1920, 2880];
const HIGH_RATE_FRAMES = [120, 240, 480, 960];
const SAMPLES_PER_MS = 48;

/** How long a packet lasts, in milliseconds. */
export function packetMs(packet) {
  const mode = packet[0] >> 3;
  const frame = mode < 12 ? LOW_RATE_FRAMES[mode % 4] : mode < 16 ? LOW_RATE_FRAMES[mode % 2] : HIGH_RATE_FRAMES[mode % 4];
  const frames = [1, 2, 2, packet[1] & 0b11_1111][packet[0] & 0b11];
  return (frame * frames) / SAMPLES_PER_MS;
}

/** The packets of a whole file, in order. Throws when it is not Ogg Opus. */
export function readOpusPackets(file) {
  const packets = [];
  let parts = [];
  for (let at = 0; at + HEADER_BYTES <= file.length;) {
    if (file.toString('latin1', at, at + 4) !== 'OggS') throw new Error('not an Ogg file');
    const segments = file.subarray(at + HEADER_BYTES, at + HEADER_BYTES + file[at + 26]);
    at += HEADER_BYTES + segments.length;
    for (const length of segments) {
      parts.push(file.subarray(at, at + length));
      at += length;
      if (length < FULL_SEGMENT) {
        packets.push(Buffer.concat(parts));
        parts = [];
      }
    }
  }
  // The first two say what is in the file, and what it is called.
  if (packets[0]?.toString('latin1', 0, 8) !== 'OpusHead') throw new Error('no Opus in this file');
  return packets.slice(2).filter((packet) => packet.length > 0);
}
