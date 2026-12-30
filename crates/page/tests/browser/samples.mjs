// Small files to upload, made here so that none has to be kept.
import { createHash } from 'node:crypto';
import { crc32, deflateSync, gzipSync } from 'node:zlib';

function chunk(type, data) {
  const body = Buffer.concat([Buffer.from(type), data]);
  const length = Buffer.alloc(4);
  length.writeUInt32BE(data.length);
  const check = Buffer.alloc(4);
  check.writeUInt32BE(crc32(body));
  return Buffer.concat([length, body, check]);
}

/** A square PNG with a gradient. Another `shade` is another picture. */
export function png(shade = 90, side = 64) {
  const header = Buffer.alloc(13);
  header.writeUInt32BE(side, 0);
  header.writeUInt32BE(side, 4);
  header.set([8, 2], 8); // Eight bits, red, green and blue.
  const rows = Array.from({ length: side }, (_, y) => [0, ...Array.from({ length: side }, (_, x) => [shade, x * 3 % 256, y * 3 % 256]).flat()]);
  return Buffer.concat([
    Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]),
    chunk('IHDR', header),
    chunk('IDAT', deflateSync(Buffer.from(rows.flat()))),
    chunk('IEND', Buffer.alloc(0)),
  ]);
}

/** The film with something in it that nobody sees, so that it is worth making lighter. */
export function heavier(film, length) {
  const head = Buffer.alloc(8);
  head.writeUInt32BE(length, 0);
  head.write('free', 4);
  return Buffer.concat([film, head, Buffer.alloc(length - head.length)]);
}

/** Half a second of silence as the soundboard wants it: mono, 48 kHz, 16 bits. */
export function wav() {
  const samples = Buffer.alloc(48_000);
  const header = Buffer.alloc(44);
  header.write('RIFF', 0);
  header.writeUInt32LE(36 + samples.length, 4);
  header.write('WAVEfmt ', 8);
  header.writeUInt32LE(16, 16);
  header.writeUInt16LE(1, 20);
  header.writeUInt16LE(1, 22);
  header.writeUInt32LE(48_000, 24);
  header.writeUInt32LE(96_000, 28);
  header.writeUInt16LE(2, 32);
  header.writeUInt16LE(16, 34);
  header.write('data', 36);
  header.writeUInt32LE(samples.length, 40);
  return Buffer.concat([header, samples]);
}

const TAR_BLOCK = 512;

function tar(files) {
  const parts = Object.entries(files).flatMap(([name, text]) => {
    const content = Buffer.from(text);
    const header = Buffer.alloc(TAR_BLOCK);
    header.write(name, 0);
    header.write(content.length.toString(8).padStart(11, '0'), 124);
    header.write('0', 156);
    header.fill(' ', 148, 156);
    const sum = header.reduce((total, byte) => total + byte, 0);
    header.write(`${sum.toString(8).padStart(6, '0')}\0 `, 148);
    return [header, content, Buffer.alloc((TAR_BLOCK - content.length % TAR_BLOCK) % TAR_BLOCK)];
  });
  return Buffer.concat([...parts, Buffer.alloc(2 * TAR_BLOCK)]);
}

/** A game whose files can be had from `address`: its manifest, and its package. */
export function game(id, address, pages) {
  const bundle = gzipSync(tar({
    'server.mjs': `export const createGamePlugin = () => ({
      createRoom: () => ({ roomId: 'room', result: null }), getState: () => null, handleCommand: () => null,
      listRooms: () => [], tick() {}, dispose() {},
    });`,
    ...pages,
  }));
  const manifest = {
    schemaVersion: 1, id, name: id, version: '1.0.0', description: 'For a test.', author: 'alice', license: 'MIT',
    minPlayers: 1, maxPlayers: 2, capabilities: {}, permissions: [],
    bundle: { url: `${address}/bundle.tar.gz`, sha256: createHash('sha256').update(bundle).digest('hex'), sizeBytes: bundle.length },
    entry: { server: 'server.mjs', client: 'web/index.html', icon: 'web/index.html', cover: 'web/index.html' },
  };
  return { manifest: JSON.stringify(manifest), bundle };
}
