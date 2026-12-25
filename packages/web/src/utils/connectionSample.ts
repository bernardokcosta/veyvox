import type { Room } from 'livekit-client';
import { discoverPeerConnections, getPublisherPC } from './livekitInternals';

export interface ConnectionSample {
  /** Round trip to the call's server. Null until the browser has measured it. */
  rttMs: number | null;
  /** Packets of voice and video lost since the last sample, in the worse direction. */
  lossPercent: number | null;
  /** What the browser believes the upload can carry. */
  uploadKbps: number | null;
  /** Video sent since the last sample, camera and screen share together. */
  videoKbps: number | null;
}

export const NO_SAMPLE: ConnectionSample = { rttMs: null, lossPercent: null, uploadKbps: null, videoKbps: null };

interface StatsReport {
  id: string;
  type: string;
  selectedCandidatePairId?: string;
  currentRoundTripTime?: number;
  fractionLost?: number;
  packetsReceived?: number;
  packetsLost?: number;
  availableOutgoingBitrate?: number;
  kind?: string;
  bytesSent?: number;
}

/**
 * Reads the few numbers a game can use, without the per-track work of
 * `useTrackStats`. Each reader keeps the counters its own loss is worked out from.
 */
export function createConnectionSampler(): (room: Room) => Promise<ConnectionSample> {
  let before = new Map<string, { received: number; lost: number }>();
  let sentBefore: { at: number; bytes: number } | null = null;
  return async (room) => {
    const counters: typeof before = new Map();
    let rttMs: number | null = null;
    let sentLoss: number | null = null;
    let uploadKbps: number | null = null;
    let videoBytes = 0;
    let received = 0;
    let lost = 0;
    const publisher = getPublisherPC(room);
    for (const connection of discoverPeerConnections(room)) {
      let reports: RTCStatsReport;
      try {
        reports = await connection.getStats();
      } catch {
        // Closed under it by a reconnect; the next sample reads the new one.
        continue;
      }
      reports.forEach((report: StatsReport) => {
        if (report.type === 'transport' && report.selectedCandidatePairId) {
          const pair = reports.get(report.selectedCandidatePairId) as StatsReport | undefined;
          if (pair?.currentRoundTripTime !== undefined) rttMs = Math.round(pair.currentRoundTripTime * 1000);
          // A connection that only receives has an estimate too, for nothing.
          if (connection === publisher && pair?.availableOutgoingBitrate !== undefined) uploadKbps = Math.round(pair.availableOutgoingBitrate / 1000);
        } else if (report.type === 'outbound-rtp' && report.kind === 'video') {
          videoBytes += report.bytesSent ?? 0;
        } else if (report.type === 'remote-inbound-rtp' && report.fractionLost !== undefined) {
          sentLoss = Math.max(sentLoss ?? 0, report.fractionLost * 100);
        } else if (report.type === 'inbound-rtp') {
          const now = { received: report.packetsReceived ?? 0, lost: report.packetsLost ?? 0 };
          counters.set(report.id, now);
          const last = before.get(report.id);
          if (!last || now.received < last.received) return;
          received += now.received - last.received;
          // Late packets take it back down.
          lost += Math.max(0, now.lost - last.lost);
        }
      });
    }
    before = counters;
    const at = performance.now();
    // Fewer bytes than before: a track went away, or the connection is a new one.
    const videoKbps = sentBefore && videoBytes >= sentBefore.bytes && at > sentBefore.at
      ? Math.round((videoBytes - sentBefore.bytes) * 8 / (at - sentBefore.at)) : null;
    sentBefore = { at, bytes: videoBytes };
    const receivedLoss = received + lost > 0 ? (lost / (received + lost)) * 100 : null;
    const worse = receivedLoss === null ? sentLoss : Math.max(receivedLoss, sentLoss ?? 0);
    return { rttMs, lossPercent: worse === null ? null : Math.round(worse * 10) / 10, uploadKbps, videoKbps };
  };
}
