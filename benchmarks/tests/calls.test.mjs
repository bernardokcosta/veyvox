import { test } from 'node:test';
import assert from 'node:assert/strict';
import { describeQuality } from '../calls/quality.mjs';
import { afterFailure, describeFailure } from '../calls/recovery.mjs';
import { speech } from '../calls/speech.mjs';

const FAILED_AT = 1000;
/** `[time, heard, connections, negotiations, pictures]`, every 100 ms. */
const healthy = [[900, 1, 2, 5, 1], [1100, 1, 2, 5, 1], [1200, 1, 2, 5, 1], [1300, 1, 2, 5, 1]];
const moved = [[900, 1, 2, 5, 1], [1100, 1, 2, 5, 1], [1200, 0, 4, 7, 0], [1300, 1, 4, 7, 0], [1400, 1, 4, 7, 1]];

test('knows who heard everybody all the time', () => {
  assert.deepEqual(afterFailure(healthy, FAILED_AT, 1), {
    connections: 0, negotiations: 0, isCut: false, recoveredAfter: 100, pictures: 1, seenAfter: null,
  });
});

test('counts until everybody is heard for good on another connection', () => {
  const flickering = [...moved.slice(0, 4), [1400, 0, 4, 7, 0], [1500, 1, 4, 7, 0]];
  assert.equal(afterFailure(moved, FAILED_AT, 1).recoveredAfter, 300);
  assert.equal(afterFailure(moved, FAILED_AT, 1).seenAfter, 400);
  assert.equal(afterFailure(flickering, FAILED_AT, 1).recoveredAfter, 500);
  assert.equal(afterFailure(moved.slice(0, 3), FAILED_AT, 1).recoveredAfter, null);
  assert.throws(() => afterFailure(moved.slice(1), FAILED_AT, 1), /Nothing was measured before/);
});

test('tells calls that a failure is about from the others', () => {
  const failure = describeFailure([{ port: 1, people: [moved, moved] }, { port: 2, people: [healthy, healthy] }], [1], FAILED_AT);
  assert.deepEqual(failure, {
    affectedRooms: 1, healthyRooms: 1, recoveredMs: 300, picturesMs: 400, peopleNotRecovered: 0, healthyCut: 0, healthyNegotiations: 0,
  });
});

test('a call that never came back is no sample that is missing', () => {
  const failure = describeFailure([{ port: 1, people: [moved, healthy] }, { port: 2, people: [moved, healthy] }], [1], FAILED_AT);
  assert.equal(failure.recoveredMs, null);
  assert.equal(failure.peopleNotRecovered, 1);
  // Somebody the failure is not about was cut off and had to connect again.
  assert.equal(failure.healthyCut, 1);
  assert.equal(failure.healthyNegotiations, 4);
});

const reading = (at, incoming, outgoing = []) => ({ at, incoming, outgoing, roundTrips: [0.02], ports: [50_000] });

test('describes what came between two readings, not since the call began', () => {
  const sound = (packets, lost, concealed) => ({
    id: 'a', kind: 'audio', packetsReceived: packets, packetsLost: lost, bytesReceived: packets * 100, jitter: 0.01,
    totalSamplesReceived: packets * 960, concealedSamples: concealed, silentConcealedSamples: 0, jitterBufferDelay: packets, jitterBufferEmittedCount: packets * 20,
  });
  const picture = { id: 'v', kind: 'video', packetsReceived: 100, packetsLost: 0, bytesReceived: 125_000, framesDecoded: 300, frameHeight: 720, freezeCount: 1, totalFreezesDuration: 0.5 };
  const quality = describeQuality([{ before: reading(0, [sound(1000, 500, 0)]), after: reading(10_000, [sound(1990, 510, 9504), picture]) }]);
  assert.equal(quality.sound.lostPercent, 1);
  assert.equal(quality.sound.madeUpPercent, 1);
  assert.equal(quality.sound.waitedMs.median, 50);
  assert.equal(quality.roundTripMs.median, 20);
  assert.deepEqual(quality.picture.framesPerSecond, { median: 30, worst: 30 });
  assert.equal(quality.picture.kbps, 100);
  assert.equal(quality.picture.frozenPercent, 5);
  assert.equal(quality.sent.video, null);
});

test('makes a sound file that is never silent', () => {
  const file = speech();
  assert.equal(file.toString('latin1', 0, 4), 'RIFF');
  assert.equal(file.readUInt32LE(40), file.length - 44);
  for (let begin = 44; begin + 9600 <= file.length; begin += 9600) {
    const loudest = Math.max(...Array.from({ length: 4800 }, (_, index) => Math.abs(file.readInt16LE(begin + index * 2))));
    assert.ok(loudest > 1000, `silent at ${begin}`);
  }
});
