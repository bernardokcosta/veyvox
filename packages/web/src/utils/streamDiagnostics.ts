import { primaryScreenTrack, type TrackStatsSnapshot, type VideoTrackStat } from '../hooks/useTrackStats';
import type { ScreenShareConfig } from '../stores/voiceStore';
import { codecAcceleration, type CodecAcceleration } from './codecAcceleration';

/** One hour at the poller's 2 s. */
export const MAX_RECORDED_SAMPLES = 1800;

const NETWORK_COLUMNS = ['second', 'pingMs', 'packetLossPercent', 'jitterMs'] as const;
const STREAM_COLUMNS = [
  'second', 'width', 'height', 'fps', 'kbps', 'codecMs', 'limitedBy', 'fpsCap',
  'droppedFrames', 'freezes', 'packetLossPercent', 'jitterMs',
] as const;

type NetworkRow = [second: number, ping: number | null, loss: number | null, jitter: number | null];
type StreamRow = [
  second: number, width: number | null, height: number | null, fps: number | null, kbps: number,
  codecMs: number | null, limitedBy: string | null, fpsCap: number | null, dropped: number | null,
  freezes: number | null, loss: number | null, jitter: number | null,
];

interface CodecChange {
  second: number;
  codec: string | null;
  implementation: string | null;
  acceleration: CodecAcceleration;
}

interface RecordedStream {
  direction: 'send' | 'receive';
  codecs: CodecChange[];
  rows: StreamRow[];
}

export interface StreamRecording {
  startedAt: number;
  samples: number;
  network: NetworkRow[];
  /** Keyed by direction and publisher identity, which never leaves this map. */
  streams: Map<string, RecordedStream>;
}

export function createStreamRecording(startedAt: number): StreamRecording {
  return { startedAt, samples: 0, network: [], streams: new Map() };
}

function round(value: number | null): number | null {
  return value === null ? null : Math.round(value * 10) / 10;
}

function addStream(recording: StreamRecording, key: string, track: VideoTrackStat, second: number, fpsCap: number | null): void {
  let stream = recording.streams.get(key);
  if (!stream) {
    stream = { direction: track.direction === 'send' ? 'send' : 'receive', codecs: [], rows: [] };
    recording.streams.set(key, stream);
  }
  const implementation = track.encoderImpl ?? track.decoderImpl;
  const acceleration = codecAcceleration(implementation, track.powerEfficient);
  const last = stream.codecs.at(-1);
  if (!last || last.codec !== track.codec || last.implementation !== implementation || last.acceleration !== acceleration) {
    stream.codecs.push({ second, codec: track.codec, implementation, acceleration });
  }
  stream.rows.push([
    second, track.width, track.height, track.fps, Math.round(track.bitrate), track.codecTimeMs,
    track.qualityLimitation === 'none' ? null : track.qualityLimitation, fpsCap,
    track.framesDroppedDelta, track.freezeCountDelta, round(track.packetLoss), track.jitter,
  ]);
}

/** Adds one poll: the network, the share being sent and every share being received. */
export function addStreamSample(
  recording: StreamRecording, snapshot: TrackStatsSnapshot, now: number, fpsCap: number | null,
): void {
  const second = Math.round((now - recording.startedAt) / 1000);
  recording.samples += 1;
  recording.network.push([second, snapshot.network.ping, round(snapshot.network.packetLoss), snapshot.network.jitter]);

  const sent = primaryScreenTrack(snapshot.videoTracks, 'send');
  if (sent) addStream(recording, 'send', sent, second, fpsCap);
  const publishers = new Set(snapshot.videoTracks
    .filter((track) => track.direction === 'recv' && track.source === 'screen_share' && track.participantIdentity)
    .map((track) => track.participantIdentity!));
  for (const identity of publishers) {
    const received = primaryScreenTrack(snapshot.videoTracks, 'recv', identity);
    if (received) addStream(recording, `recv:${identity}`, received, second, null);
  }
}

function numbers(values: Array<number | null>): number[] {
  return values.filter((value): value is number => value !== null);
}

function median(values: Array<number | null>): number | null {
  const sorted = numbers(values).sort((a, b) => a - b);
  if (sorted.length === 0) return null;
  const middle = Math.floor(sorted.length / 2);
  return round(sorted.length % 2 ? sorted[middle]! : (sorted[middle - 1]! + sorted[middle]!) / 2);
}

function sum(values: Array<number | null>): number | null {
  const present = numbers(values);
  return present.length === 0 ? null : present.reduce((total, value) => total + value, 0);
}

function count(values: Array<string | null>): Record<string, number> {
  const counts: Record<string, number> = {};
  for (const value of values) if (value !== null) counts[value] = (counts[value] ?? 0) + 1;
  return counts;
}

function summarize({ rows }: RecordedStream) {
  const fps = numbers(rows.map((row) => row[3]));
  return {
    medianFps: median(fps),
    minimumFps: fps.length === 0 ? null : fps.reduce((lowest, value) => Math.min(lowest, value)),
    medianKbps: median(rows.map((row) => row[4])),
    medianCodecMs: median(rows.map((row) => row[5])),
    samplesByResolution: count(rows.map((row) => (row[1] && row[2] ? `${row[1]}x${row[2]}` : null))),
    samplesByLimit: count(rows.map((row) => row[6])),
    droppedFrames: sum(rows.map((row) => row[8])),
    freezes: sum(rows.map((row) => row[9])),
  };
}

/** The recording as the text a member copies: numbers and codec names, nobody's name, id or address. */
export function serializeStreamRecording(
  recording: StreamRecording, requested: ScreenShareConfig, userAgent: string,
): string {
  return JSON.stringify({
    format: 'veyvox-stream-diagnostics',
    version: 1,
    startedAt: new Date(recording.startedAt).toISOString(),
    samples: recording.samples,
    userAgent,
    // The browser does not tell a page these; fill them in when comparing runs.
    machine: { gpu: null, driver: null, displayHz: null, game: null },
    requested: {
      codec: requested.codec, height: requested.height, fps: requested.fps, mode: requested.mode,
      customBitrateKbps: requested.customBitrateKbps, forceSdr: requested.forceSdr,
    },
    networkColumns: NETWORK_COLUMNS,
    network: recording.network,
    streamColumns: STREAM_COLUMNS,
    streams: [...recording.streams.values()].map((stream) => ({
      direction: stream.direction,
      summary: summarize(stream),
      codecs: stream.codecs,
      rows: stream.rows,
    })),
  });
}
