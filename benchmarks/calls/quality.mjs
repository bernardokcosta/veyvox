// What two readings of a browser say about the time between them.
import { median, round } from '../lib/numbers.mjs';

const KILO = 1000;
const isOf = (kind) => (stream) => stream.kind === kind;
/** Streams are few: the middle one and the worst say it. */
const most = (values, digits = 1) => ({ median: round(median(values), digits), worst: round(Math.max(...values), digits) });
const least = (values, digits = 1) => ({ median: round(median(values), digits), worst: round(Math.min(...values), digits) });
const sum = (values) => values.reduce((total, value) => total + value, 0);

/** Each stream with how much its counters grew. One that is new began at nothing. */
function growth(before, after) {
  const old = new Map(before.map((stream) => [stream.id, stream]));
  return after.map((stream) => ({
    ...stream,
    grew: (name) => (stream[name] ?? 0) - (old.get(stream.id)?.[name] ?? 0),
  }));
}

/** @param readings `[{ before, after }]`, one for each person */
export function describeQuality(readings) {
  const incoming = [];
  const outgoing = [];
  for (const { before, after } of readings) {
    const seconds = (after.at - before.at) / KILO;
    const each = (streams) => streams.map((stream) => ({ ...stream, seconds }));
    incoming.push(...each(growth(before.incoming, after.incoming)));
    outgoing.push(...each(growth(before.outgoing, after.outgoing)));
  }
  const [sounds, pictures] = [incoming.filter(isOf('audio')), incoming.filter(isOf('video'))];
  const share = (streams, part, whole) => {
    const total = sum(streams.map((stream) => stream.grew(whole)));
    return total ? round(100 * sum(streams.map(part)) / total, 3) : null;
  };
  const lost = (streams) => {
    const [gone, came] = [sum(streams.map((stream) => stream.grew('packetsLost'))), sum(streams.map((stream) => stream.grew('packetsReceived')))];
    return gone + came ? round(100 * gone / (gone + came), 3) : null;
  };
  const waited = (streams) => most(streams.filter((stream) => stream.grew('jitterBufferEmittedCount') > 0)
    .map((stream) => KILO * stream.grew('jitterBufferDelay') / stream.grew('jitterBufferEmittedCount')));

  return {
    roundTripMs: most(readings.flatMap(({ after }) => after.roundTrips).filter(Number.isFinite).map((time) => time * KILO)),
    sound: {
      streams: sounds.length,
      kbps: round(sum(sounds.map((stream) => stream.grew('bytesReceived') * 8 / KILO / stream.seconds)), 0),
      lostPercent: lost(sounds),
      // What the browser had to make up, which is what somebody hears of a loss.
      madeUpPercent: share(sounds, (stream) => stream.grew('concealedSamples') - stream.grew('silentConcealedSamples'), 'totalSamplesReceived'),
      jitterMs: most(sounds.map(({ jitter }) => jitter * KILO)),
      waitedMs: waited(sounds),
    },
    picture: pictures.length === 0 ? null : {
      streams: pictures.length,
      kbps: round(sum(pictures.map((stream) => stream.grew('bytesReceived') * 8 / KILO / stream.seconds)), 0),
      lostPercent: lost(pictures),
      framesPerSecond: least(pictures.map((stream) => stream.grew('framesDecoded') / stream.seconds)),
      height: least(pictures.map(({ frameHeight }) => frameHeight ?? 0), 0),
      freezes: sum(pictures.map((stream) => stream.grew('freezeCount'))),
      frozenPercent: round(100 * sum(pictures.map((stream) => stream.grew('totalFreezesDuration') / stream.seconds)) / pictures.length, 2),
      waitedMs: waited(pictures),
    },
    sent: Object.fromEntries(['audio', 'video'].map((kind) => {
      const streams = outgoing.filter(isOf(kind)).filter((stream) => stream.grew('packetsSent') > 0);
      return [kind, streams.length === 0 ? null : {
        streams: streams.length,
        kbps: round(sum(streams.map((stream) => stream.grew('bytesSent') * 8 / KILO / stream.seconds)), 0),
        codecs: [...new Set(streams.map(({ codec }) => codec))].join(', '),
        encoders: [...new Set(streams.map(({ encoderImplementation }) => encoderImplementation).filter(Boolean))].join(', '),
        limitedBy: [...new Set(streams.map(({ qualityLimitationReason }) => qualityLimitationReason).filter(Boolean))].join(', '),
      }];
    })),
  };
}
