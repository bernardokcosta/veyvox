import assert from 'node:assert/strict';
import test from 'node:test';
import { packetMs, readOpusPackets } from '../examples/bots/ogg.mjs';

/** A page of an Ogg file with these segments. */
function page(...segments) {
  const head = Buffer.alloc(27);
  head.write('OggS', 0, 'latin1');
  head[26] = segments.length;
  return Buffer.concat([head, Buffer.from(segments.map((segment) => segment.length)), ...segments]);
}

const HEADERS = [page(Buffer.from('OpusHead')), page(Buffer.from('OpusTags'))];

test('reads the packets of an Ogg Opus file, without its two headers', () => {
  const file = Buffer.concat([...HEADERS, page(Buffer.from([1, 2]), Buffer.from([3]))]);
  assert.deepEqual(readOpusPackets(file), [Buffer.from([1, 2]), Buffer.from([3])]);
});

test('joins a packet that goes on in the next segment and the next page', () => {
  const file = Buffer.concat([...HEADERS, page(Buffer.alloc(255, 1), Buffer.alloc(255, 2)), page(Buffer.from([3]))]);
  assert.deepEqual(readOpusPackets(file).map(({ length }) => length), [511]);
});

test('refuses what is not Ogg Opus', () => {
  assert.throws(() => readOpusPackets(Buffer.alloc(100)), /not an Ogg file/);
  assert.throws(() => readOpusPackets(page(Buffer.from('fishead'))), /no Opus/);
});

test('knows how long a packet lasts', () => {
  assert.equal(packetMs(Buffer.from([0b1111_1000])), 20);
  assert.equal(packetMs(Buffer.from([0b1111_1001])), 40);
  assert.equal(packetMs(Buffer.from([0b0001_1000])), 60);
  assert.equal(packetMs(Buffer.from([0b1110_0011, 4])), 10);
});
