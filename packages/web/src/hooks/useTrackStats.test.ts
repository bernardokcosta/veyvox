import { act, renderHook } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { Track } from 'livekit-client';
import { primaryScreenTrack, useTrackStats, type VideoTrackStat } from './useTrackStats';

const mocks = vi.hoisted(() => ({ getActiveRoom: vi.fn(), discoverPeerConnections: vi.fn() }));
vi.mock('./useLiveKit', () => ({ getActiveRoom: mocks.getActiveRoom }));
vi.mock('../utils/livekitInternals', async importOriginal => ({
  ...await importOriginal<typeof import('../utils/livekitInternals')>(),
  discoverPeerConnections: mocks.discoverPeerConnections,
}));

afterEach(() => { vi.useRealTimers(); vi.clearAllMocks(); });

/** One room with a screen share whose two layers and one voice are readable. */
function mockRoom(outbound: () => object[], inbound: () => object[] = () => []) {
  const report = (entries: object[]) => new Map(entries.map((entry, index) => [String(index), entry]));
  const share = { id: 'share', kind: 'video', readyState: 'live', getSettings: () => ({}) };
  const voice = { id: 'voice', kind: 'audio' };
  mocks.getActiveRoom.mockReturnValue({
    localParticipant: { trackPublications: new Map([['screen', { source: Track.Source.ScreenShare, track: { mediaStreamTrack: share } }]]) },
    remoteParticipants: new Map([['p', {
      identity: '7:ann', trackPublications: new Map([['mic', { source: Track.Source.Microphone, track: { mediaStreamTrack: voice } }]]),
    }]]),
  });
  const getStats = vi.fn(async () => new Map());
  mocks.discoverPeerConnections.mockReturnValue([{
    getStats,
    getSenders: () => [{ track: share, getParameters: () => ({ encodings: [{ active: true }] }), getStats: async () => report(outbound()) }],
    getReceivers: () => [{ track: voice, getStats: async () => report(inbound()) }],
  }]);
  return getStats;
}

const layer = (ssrc: number, height: number, bytesSent: number, extra: object = {}) => ({
  type: 'outbound-rtp', kind: 'video', ssrc, bytesSent, frameWidth: height * 16 / 9, frameHeight: height, ...extra,
});

describe('screen share layers', () => {
  it('describes the share by its full layer, and by the light one while the full one is paused', async () => {
    vi.useFakeTimers();
    let full = 1000;
    let light = 1000;
    mockRoom(() => [
      layer(1, 540, light),
      layer(2, 1080, full, { framesEncoded: full / 100, totalEncodeTime: full / 20_000, powerEfficientEncoder: true, encoderImplementation: 'MediaFoundation' }),
    ]);
    const { result, unmount } = renderHook(() => useTrackStats(true));
    const next = async (fullBytes: number) => {
      full += fullBytes; light += 1000;
      await act(async () => { await vi.advanceTimersByTimeAsync(2_000); });
      return primaryScreenTrack(result.current!.videoTracks, 'send');
    };
    await act(async () => {});
    expect(primaryScreenTrack(result.current!.videoTracks, 'send')).toMatchObject({ height: 1080, codecTimeMs: null });
    expect(await next(10_000)).toMatchObject({ height: 1080, powerEfficient: true, codecTimeMs: 5 });
    // Nobody needs the full layer: the browser names no encoder for the light one here.
    expect(await next(0)).toMatchObject({ height: 540, powerEfficient: null, encoderImpl: null, codecTimeMs: null });
    unmount();
  });

  it('starts over instead of reporting negative figures when the counters restart', async () => {
    vi.useFakeTimers();
    let entry = layer(1, 1080, 50_000, { framesEncoded: 600, totalEncodeTime: 3 });
    mockRoom(() => [entry]);
    const { result, unmount } = renderHook(() => useTrackStats(true));
    await act(async () => {});
    entry = layer(1, 1080, 100, { framesEncoded: 2, totalEncodeTime: 0.01 });
    await act(async () => { await vi.advanceTimersByTimeAsync(2_000); });
    expect(result.current!.videoTracks[0]).toMatchObject({ bitrate: 0, fps: null, codecTimeMs: null });
    unmount();
  });

  it('matches a received share by its publisher', () => {
    const track = (participantIdentity: string, height: number) => ({
      source: 'screen_share', direction: 'recv', participantIdentity, bitrate: 1, width: height, height,
    }) as VideoTrackStat;
    const tracks = [track('1:a', 720), track('2:b', 1080)];
    expect(primaryScreenTrack(tracks, 'recv', '1:a')?.height).toBe(720);
    expect(primaryScreenTrack(tracks, 'send')).toBeNull();
  });
});

describe('call stats', () => {
  it('says that a relay carries the call and how it is reached', async () => {
    vi.useFakeTimers();
    const getStats = mockRoom(() => []);
    const connect = (local: object) => getStats.mockResolvedValue(new Map<string, object>([
      ['t', { type: 'transport', selectedCandidatePairId: 'p' }],
      ['p', { id: 'p', type: 'candidate-pair', state: 'succeeded', nominated: true, localCandidateId: 'l', remoteCandidateId: 'r' }],
      ['l', local], ['r', { type: 'remote-candidate', protocol: 'udp', candidateType: 'host', address: '10.0.0.1', port: 1 }],
    ]) as never);
    connect({ type: 'local-candidate', protocol: 'udp', candidateType: 'host' });
    const { result, unmount } = renderHook(() => useTrackStats(true));
    await act(async () => {});
    expect(result.current!.network).toMatchObject({ protocol: 'udp', candidateType: 'host' });
    connect({ type: 'local-candidate', protocol: 'udp', relayProtocol: 'tls', candidateType: 'relay' });
    await act(async () => { await vi.advanceTimersByTimeAsync(2_000); });
    expect(result.current!.network).toMatchObject({ protocol: 'tls', candidateType: 'relay' });
    unmount();
  });

  it('forgets packet loss once the network recovers', async () => {
    vi.useFakeTimers();
    let packetsReceived = 100;
    let packetsLost = 0;
    mockRoom(() => [], () => [{ type: 'inbound-rtp', kind: 'audio', ssrc: 9, bytesReceived: packetsReceived, packetsReceived, packetsLost }]);
    const { result, unmount } = renderHook(() => useTrackStats(true));
    const next = async (received: number, lost: number) => {
      packetsReceived += received; packetsLost += lost;
      await act(async () => { await vi.advanceTimersByTimeAsync(2_000); });
      return result.current!.network.packetLoss;
    };
    await act(async () => {});
    expect(await next(90, 10)).toBe(10);
    expect(await next(100, 0)).toBe(0);
    unmount();
  });

  it('reads the connection once for every open surface and stops with the last one', async () => {
    vi.useFakeTimers();
    const getStats = mockRoom(() => []);
    const first = renderHook(() => useTrackStats(true));
    await act(async () => {});
    const second = renderHook(() => useTrackStats(true));
    expect(second.result.current).toBe(first.result.current);
    first.unmount();
    await act(async () => { await vi.advanceTimersByTimeAsync(2_000); });
    expect(getStats).toHaveBeenCalledTimes(2);
    second.unmount();
    await vi.advanceTimersByTimeAsync(10_000);
    expect(getStats).toHaveBeenCalledTimes(2);
  });
});

describe('screen-share fallback stats', () => {
  it('reports the active cloned H.264 encoder under screen share and omits a paused HEVC primary', async () => {
    vi.useFakeTimers();
    const primary = {
      track: { id: 'hevc', kind: 'video' },
      getParameters: () => ({ encodings: [{ active: false }] }),
      getStats: vi.fn().mockResolvedValue(new Map()),
    };
    const backup = {
      track: { id: 'h264-backup', kind: 'video' },
      getParameters: () => ({ encodings: [{ active: true }] }),
      getStats: vi.fn().mockResolvedValue(new Map([
        ['codec', { id: 'codec', type: 'codec', mimeType: 'video/H264' }],
        ['outbound', {
          type: 'outbound-rtp', kind: 'video', ssrc: 2, codecId: 'codec', bytesSent: 1000,
          frameWidth: 1280, frameHeight: 720, framesEncoded: 60, encoderImplementation: 'PlatformEncoder',
        }],
      ])),
    };
    mocks.getActiveRoom.mockReturnValue({
      localParticipant: { trackPublications: new Map([['screen', {
        source: Track.Source.ScreenShare,
        track: {
          mediaStreamTrack: primary.track,
          simulcastCodecs: new Map([['h264', { mediaStreamTrack: backup.track }]]),
        },
      }]]) },
      remoteParticipants: new Map(),
    });
    mocks.discoverPeerConnections.mockReturnValue([{
      getStats: async () => new Map(), getSenders: () => [primary, backup], getReceivers: () => [],
    }]);

    const { result, unmount } = renderHook(() => useTrackStats(true));
    await act(async () => {});

    expect(result.current?.videoTracks).toEqual([expect.objectContaining({
      source: 'screen_share', direction: 'send', codec: 'H264', encoderImpl: 'PlatformEncoder',
    })]);
    expect(primary.getStats).not.toHaveBeenCalled();
    unmount();
  });

  it('never starts a second read while one is still running', async () => {
    vi.useFakeTimers();
    let finish = () => {};
    const getStats = vi.fn(() => new Promise<Map<string, unknown>>((resolve) => { finish = () => resolve(new Map()); }));
    mocks.getActiveRoom.mockReturnValue({ localParticipant: { trackPublications: new Map() }, remoteParticipants: new Map() });
    mocks.discoverPeerConnections.mockReturnValue([{ getStats, getSenders: () => [], getReceivers: () => [] }]);
    const { unmount } = renderHook(() => useTrackStats(true));
    await act(async () => { await vi.advanceTimersByTimeAsync(20_000); });
    expect(getStats).toHaveBeenCalledTimes(1);
    await act(async () => { finish(); await vi.advanceTimersByTimeAsync(2_000); });
    expect(getStats).toHaveBeenCalledTimes(2);
    unmount();
  });
});
