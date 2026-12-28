import { beforeEach, describe, expect, it, vi } from 'vitest';
import type { TrackStatsSnapshot, VideoTrackStat } from '../hooks/useTrackStats';
import { MAX_RECORDED_SAMPLES } from '../utils/streamDiagnostics';
import { useStreamDiagnosticsStore } from './streamDiagnosticsStore';
import { setCallMedia } from '../voice/currentCall';
import { FakeCall } from '../voice/testing';
import { useVoiceStore } from './voiceStore';

const mocks = vi.hoisted(() => ({
  listeners: new Set<(snapshot: unknown) => void>(),
}));
vi.mock('../audio/AudioManager', () => ({ AudioManager: { getInstance: () => ({}) } }));
vi.mock('../hooks/useTrackStats', async (importOriginal) => ({
  ...await importOriginal<typeof import('../hooks/useTrackStats')>(),
  subscribeTrackStats: (listener: (snapshot: unknown) => void) => {
    mocks.listeners.add(listener);
    return () => mocks.listeners.delete(listener);
  },
}));

function screen(overrides: Partial<VideoTrackStat>): VideoTrackStat {
  return {
    key: 'out-1', direction: 'send', source: 'screen_share', participantIdentity: null, participantName: null,
    bitrate: 8000, codec: 'H264', encoderImpl: null, decoderImpl: null, powerEfficient: null, codecTimeMs: null,
    width: 1920, height: 1080, fps: 60, qualityLimitation: null, simulcastLayer: null, packetLoss: null, jitter: null,
    qpSumDelta: null, nackCountDelta: null, pliCountDelta: null, freezeCountDelta: null, framesDroppedDelta: null,
    ...overrides,
  };
}

function snapshot(...videoTracks: VideoTrackStat[]): TrackStatsSnapshot {
  return {
    network: { ping: 20, packetLoss: 0, jitter: 3, serverAddress: '203.0.113.9', protocol: 'udp', candidateType: 'host' },
    audioTracks: [], videoTracks,
  };
}

const poll = (value: TrackStatsSnapshot | null) => { for (const listener of [...mocks.listeners]) listener(value); };
const recorder = () => useStreamDiagnosticsStore.getState();

beforeEach(() => {
  recorder().stop();
  setCallMedia(new FakeCall().media);
  useStreamDiagnosticsStore.setState({ recording: false, seconds: 0, result: null });
  useVoiceStore.setState({ screenShareFpsCap: null });
});

describe('stream stats recording', () => {
  it('summarizes sent and received shares without saying whose they are', () => {
    recorder().start();
    poll(snapshot(
      screen({ key: 'light', width: 960, height: 540, fps: 30 }),
      screen({ powerEfficient: true, encoderImpl: 'MediaFoundation', codecTimeMs: 4 }),
      screen({ direction: 'recv', participantIdentity: '420042', participantName: 'mallory', fps: 55, freezeCountDelta: 1 }),
    ));
    useVoiceStore.setState({ screenShareFpsCap: 30 });
    poll(snapshot(screen({ encoderImpl: 'OpenH264', fps: 30, codecTimeMs: 12, qualityLimitation: 'cpu' })));
    recorder().stop();

    const text = recorder().result!;
    expect(text).not.toMatch(/mallory|420042|203\.0\.113/);
    const report = JSON.parse(text);
    expect(report.streams).toHaveLength(2);
    expect(report.streams[0]).toMatchObject({
      direction: 'send',
      summary: { medianFps: 45, minimumFps: 30, medianCodecMs: 8, samplesByResolution: { '1920x1080': 2 }, samplesByLimit: { cpu: 1 } },
      codecs: [{ implementation: 'MediaFoundation', acceleration: 'hardware' }, { implementation: 'OpenH264', acceleration: 'software' }],
    });
    const capColumn = report.streamColumns.indexOf('fpsCap');
    expect(report.streams[0].rows.map((row: unknown[]) => row[capColumn])).toEqual([null, 30]);
    expect(report.streams[1]).toMatchObject({ direction: 'receive', summary: { medianFps: 55, freezes: 1 } });
  });

  it('reads nothing until asked, rides out a reconnect and ends with the call', () => {
    expect(mocks.listeners.size).toBe(0);
    recorder().start();
    expect(mocks.listeners.size).toBe(1);
    poll(snapshot(screen({})));
    poll(null);
    expect(recorder().recording).toBe(true);
    setCallMedia(null);
    poll(null);
    expect(recorder().recording).toBe(false);
    expect(mocks.listeners.size).toBe(0);
    expect(JSON.parse(recorder().result!).samples).toBe(1);
    recorder().start();
    expect(recorder().recording).toBe(false);
  });

  it('stops by itself at the sample limit', () => {
    recorder().start();
    const sample = snapshot(screen({}));
    for (let i = 0; i < MAX_RECORDED_SAMPLES + 5; i += 1) poll(sample);
    expect(recorder().recording).toBe(false);
    expect(mocks.listeners.size).toBe(0);
    expect(JSON.parse(recorder().result!).samples).toBe(MAX_RECORDED_SAMPLES);
  });
});
