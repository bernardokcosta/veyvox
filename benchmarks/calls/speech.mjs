// A sound that a browser takes for somebody speaking, made here so that no recording has to be kept.

const RATE = 48_000;
const SECONDS = 8;
const LOUDNESS = 0.3;

/** A WAV file: a voice of about 130 Hz with its overtones, four syllables in a second, and no pause. */
export function speech() {
  const samples = Buffer.alloc(RATE * SECONDS * 2);
  let phase = 0;
  for (let index = 0; index < RATE * SECONDS; index += 1) {
    const time = index / RATE;
    phase += 2 * Math.PI * (130 + 25 * Math.sin(2 * Math.PI * 0.5 * time)) / RATE;
    const syllable = 0.55 + 0.45 * Math.sin(2 * Math.PI * 4 * time);
    let value = 0;
    for (let overtone = 1; overtone <= 20; overtone += 1) value += Math.sin(phase * overtone) / overtone;
    samples.writeInt16LE(Math.round(32_767 * LOUDNESS * syllable * value / 2), index * 2);
  }
  const header = Buffer.alloc(44);
  header.write('RIFF', 0);
  header.writeUInt32LE(36 + samples.length, 4);
  header.write('WAVEfmt ', 8);
  header.writeUInt32LE(16, 16);
  header.writeUInt16LE(1, 20);
  header.writeUInt16LE(1, 22);
  header.writeUInt32LE(RATE, 24);
  header.writeUInt32LE(RATE * 2, 28);
  header.writeUInt16LE(2, 32);
  header.writeUInt16LE(16, 34);
  header.write('data', 36);
  header.writeUInt32LE(samples.length, 40);
  return Buffer.concat([header, samples]);
}
