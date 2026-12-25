import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import type { Room } from 'livekit-client';
import { createConnectionSampler, NO_SAMPLE } from './connectionSample';

const { connections, publisher } = vi.hoisted(() => ({ connections: vi.fn(), publisher: vi.fn() }));
vi.mock('./livekitInternals', () => ({ discoverPeerConnections: connections, getPublisherPC: publisher }));

let reports: Record<string, object>;
const room = {} as Room;

beforeEach(() => {
  vi.useFakeTimers({ toFake: ['performance', 'setTimeout'] });
  const connection = { getStats: async () => new Map(Object.entries(reports).map(([id, report]) => [id, { id, ...report }])) };
  connections.mockReturnValue([connection]);
  publisher.mockReturnValue(connection);
});
afterEach(() => { vi.useRealTimers(); });

function call({ received = 100, lost = 0, sent = 0, rtt = 0.0421, fractionLost = 0 } = {}) {
  reports = {
    transport: { type: 'transport', selectedCandidatePairId: 'used' },
    idle: { type: 'candidate-pair', currentRoundTripTime: 9, availableOutgoingBitrate: 1 },
    used: { type: 'candidate-pair', currentRoundTripTime: rtt, availableOutgoingBitrate: 2_000_000 },
    voice: { type: 'inbound-rtp', kind: 'audio', packetsReceived: received, packetsLost: lost },
    share: { type: 'outbound-rtp', kind: 'video', bytesSent: sent },
    mic: { type: 'outbound-rtp', kind: 'audio', bytesSent: 1e9 },
    heard: { type: 'remote-inbound-rtp', fractionLost },
  };
}

it('reads the round trip and the upload of the connection in use', async () => {
  call();
  expect(await createConnectionSampler()(room)).toEqual({ rttMs: 42, lossPercent: 0, uploadKbps: 2000, videoKbps: null });
});

it('takes the upload only from the connection that sends', async () => {
  call();
  publisher.mockReturnValue(null);
  expect(await createConnectionSampler()(room)).toMatchObject({ rttMs: 42, uploadKbps: null });
});

it('reports loss and video since the last sample, and the worse direction', async () => {
  const sample = createConnectionSampler();
  call({ received: 1000, lost: 500, sent: 50_000 });
  await sample(room);
  vi.advanceTimersByTime(1_000);
  call({ received: 1095, lost: 505, sent: 175_000 });
  expect(await sample(room)).toMatchObject({ lossPercent: 5, videoKbps: 1000 });
  vi.advanceTimersByTime(1_000);
  call({ received: 1200, lost: 505, sent: 175_000, fractionLost: 0.125 });
  expect(await sample(room)).toMatchObject({ lossPercent: 12.5, videoKbps: 0 });
});

it('does not take the counters of a new connection for loss or video', async () => {
  const sample = createConnectionSampler();
  call({ received: 5000, lost: 10, sent: 900_000 });
  await sample(room);
  vi.advanceTimersByTime(1_000);
  call({ received: 10, lost: 8, sent: 100 });
  expect(await sample(room)).toMatchObject({ lossPercent: 0, videoKbps: null });
});

it('has nothing to say while the connection is replaced', async () => {
  connections.mockReturnValue([{ getStats: () => Promise.reject(new Error('closed')) }]);
  expect(await createConnectionSampler()(room)).toMatchObject({ rttMs: null, lossPercent: null, uploadKbps: null });
  expect(NO_SAMPLE.rttMs).toBeNull();
});
