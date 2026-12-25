import { useState, useEffect } from 'react';
import { Track } from 'livekit-client';
import { getActiveRoom } from './useLiveKit';
import { discoverPeerConnections, getPublishedMediaStreamTracks, isRtpSenderActive } from '../utils/livekitInternals';
import { countWork } from '../utils/gamePerf';

// ── Types ──

type TrackSource = 'microphone' | 'camera' | 'screen_share' | 'screen_share_audio' | 'unknown';
type TrackDirection = 'send' | 'recv';

export interface AudioTrackStat {
  key: string;
  direction: TrackDirection;
  source: TrackSource;
  /** LiveKit identity of the publisher; the only safe key to match a track to a participant. */
  participantIdentity: string | null;
  participantName: string | null;
  bitrate: number;
  codec: string | null;
  packetLoss: number | null;
  jitter: number | null;
}

export interface VideoTrackStat {
  key: string;
  direction: TrackDirection;
  source: TrackSource;
  /** LiveKit identity of the publisher; the only safe key to match a track to a participant. */
  participantIdentity: string | null;
  participantName: string | null;
  bitrate: number;
  codec: string | null;
  encoderImpl: string | null;
  decoderImpl: string | null;
  /** The browser's word on whether the codec runs on the video engine; null when it says nothing. */
  powerEfficient: boolean | null;
  /** Average time to encode (send) or decode (receive) one frame since the last sample, ms. */
  codecTimeMs: number | null;
  width: number | null;
  height: number | null;
  fps: number | null;
  qualityLimitation: string | null;
  simulcastLayer: string | null;
  packetLoss: number | null;
  jitter: number | null;
  qpSumDelta: number | null;
  nackCountDelta: number | null;
  pliCountDelta: number | null;
  freezeCountDelta: number | null;
  framesDroppedDelta: number | null;
}

/**
 * Network-level WebRTC stats for the active ICE transport.
 *
 * `serverAddress`, `protocol`, and `candidateType` may legitimately remain null
 * on strict LANs where Chrome's mDNS IP obfuscation masks candidate-pair addresses.
 * When ICE candidates use mDNS hostnames (e.g. "abcd-1234.local") instead of raw IPs,
 * the browser's stats API returns the obfuscated hostname and we cannot resolve the
 * underlying address. This is a known WebRTC platform limitation, not a bug in our code.
 */
export interface NetworkStats {
  ping: number | null;
  /** Percent lost over all received tracks since the last sample, so a recovery shows. */
  packetLoss: number | null;
  jitter: number | null;
  serverAddress: string | null;
  /** How the media travels: `udp`, `tcp`, or through a relay (TURN) also `tls`. */
  protocol: string | null;
  /** `relay` when a TURN server carries the call; otherwise what the server's own candidate is. */
  candidateType: string | null;
}

export interface TrackStatsSnapshot {
  network: NetworkStats;
  audioTracks: AudioTrackStat[];
  videoTracks: VideoTrackStat[];
}

// ── Internal types ──

interface TrackIdentity {
  source: TrackSource;
  direction: TrackDirection;
  participantIdentity: string | null;
  participantName: string | null;
}

interface PrevSample {
  bytes: number;
  frames: number;
  timestamp: number;
  packetsRecv: number;
  packetsLost: number;
  qpSum: number;
  nackCount: number;
  pliCount: number;
  freezeCount: number;
  codecSeconds: number;
  framesDropped: number;
}

// ── Helpers ──

/** Growth of a cumulative counter; null when it is missing or restarted. */
function counterDelta(current: number | undefined, previous: number | undefined): number | null {
  if (current === undefined || previous === undefined || current < previous) return null;
  return current - previous;
}

function averageCodecTimeMs(
  codecSeconds: number | undefined, frames: number | undefined, previous: PrevSample | undefined,
): number | null {
  const seconds = counterDelta(codecSeconds, previous?.codecSeconds);
  const frameCount = counterDelta(frames, previous?.frames);
  return seconds === null || !frameCount ? null : Math.round((seconds / frameCount) * 10_000) / 10;
}

/**
 * The layer that stands for a screen share. An H.264 share is sent twice, full
 * and light, and the browser lists them in no promised order; either one can be
 * paused while nobody watches it.
 */
export function primaryScreenTrack(
  tracks: readonly VideoTrackStat[], direction: TrackDirection, participantIdentity?: string,
): VideoTrackStat | null {
  const candidates = tracks.filter((track) => track.source === 'screen_share' && track.direction === direction
    && (participantIdentity === undefined || track.participantIdentity === participantIdentity));
  const flowing = candidates.filter((track) => track.bitrate > 0);
  const area = (track: VideoTrackStat) => (track.width ?? 0) * (track.height ?? 0);
  return (flowing.length > 0 ? flowing : candidates)
    .reduce<VideoTrackStat | null>((best, track) => (!best || area(track) > area(best) ? track : best), null);
}

function mapSource(lkSource: Track.Source): TrackSource {
  switch (lkSource) {
    case Track.Source.Microphone: return 'microphone';
    case Track.Source.Camera: return 'camera';
    case Track.Source.ScreenShare: return 'screen_share';
    case Track.Source.ScreenShareAudio: return 'screen_share_audio';
    default: return 'unknown';
  }
}

function parseUsername(identity: string): string {
  const parts = identity.split(':');
  return parts[1] ?? identity;
}

/** Determine media kind from a WebRTC stats report (handles both spec and legacy fields). */
function reportKind(report: any): 'audio' | 'video' | null {
  const k = report.kind ?? report.mediaType;
  if (k === 'audio' || k === 'video') return k;
  return null;
}

function inferSimulcastLayer(width: number | null, height: number | null): string | null {
  if (height !== null && height > 0) {
    if (height >= 1000) return 'High';
    if (height >= 700) return 'Medium';
    return 'Low';
  }
  if (width !== null && width > 0) return 'Low';
  return null;
}

// ── Poller ──

/** Reads the active room every 2 s until the returned function is called. */
function pollTrackStats(onSnapshot: (snapshot: TrackStatsSnapshot | null) => void): () => void {
  const prev = new Map<string, PrevSample>();
  let stopped = false;
  let timer: ReturnType<typeof setTimeout> | undefined;
  const publish = (next: TrackStatsSnapshot | null) => { if (!stopped) onSnapshot(next); };

  const poll = async () => {
    const room = getActiveRoom();
    if (!room) {
      publish(null);
      return;
    }

    const pcs = discoverPeerConnections(room as any);
    if (pcs.length === 0) {
      publish(null);
      return;
    }

    countWork('statsPoll');
    const now = performance.now();

    // ── Step A: Network stats + codec map from pc.getStats() ──
    const network: NetworkStats = {
      ping: null,
      packetLoss: null,
      jitter: null,
      serverAddress: null,
      protocol: null,
      candidateType: null,
    };

    // Global codec map across all PCs
    const globalCodecMap = new Map<string, string>();

    for (const pc of pcs) {
      let reports: RTCStatsReport;
      try {
        reports = await pc.getStats();
      } catch {
        continue;
      }

      // Pass 1: Collect codecs, find transport's selected candidate pair
      let selectedPairId: string | null = null;
      reports.forEach((report: any) => {
        if (report.type === 'codec') {
          globalCodecMap.set(report.id, report.mimeType?.split('/')[1] ?? report.mimeType ?? '');
        }
        if (report.type === 'transport' && report.selectedCandidatePairId) {
          selectedPairId = report.selectedCandidatePairId;
        }
      });

      // Pass 2: Resolve active candidate pair (three-tier fallback)
      let activePair: any = null;
      if (selectedPairId) {
        // Tier 1: Spec-correct — transport points directly to the active pair
        activePair = reports.get(selectedPairId);
      }
      if (!activePair) {
        // Tier 2: Active-bytes heuristic — the pair carrying the most data IS
        // the active transport, regardless of state label or mDNS obfuscation
        let maxBytes = 0;
        reports.forEach((report: any) => {
          if (report.type === 'candidate-pair') {
            const total = (report.bytesSent ?? 0) + (report.bytesReceived ?? 0);
            if (total > maxBytes) {
              maxBytes = total;
              activePair = report;
            }
          }
        });
      }
      if (!activePair) {
        // Tier 3: Legacy fallback — first pair with state succeeded or in-progress
        reports.forEach((report: any) => {
          if (report.type === 'candidate-pair' && !activePair) {
            if (report.state === 'succeeded' || report.state === 'in-progress') {
              activePair = report;
            }
          }
        });
      }

      // Pass 3: Extract network info from active pair
      if (activePair) {
        if (activePair.currentRoundTripTime != null) {
          network.ping = Math.round(activePair.currentRoundTripTime * 1000);
        }
        if (!network.serverAddress && activePair.remoteCandidateId) {
          const remoteCandidate = reports.get(activePair.remoteCandidateId);
          if (remoteCandidate) {
            const addr = remoteCandidate.address || remoteCandidate.ip;
            if (addr) {
              network.serverAddress = addr;
              network.protocol = remoteCandidate.protocol ?? null;
              network.candidateType = remoteCandidate.candidateType ?? null;
            }
          }
          // Only this side's candidate tells that a relay is in between, and how it is reached.
          const localCandidate = reports.get(activePair.localCandidateId);
          if (localCandidate?.candidateType === 'relay') {
            network.protocol = localCandidate.relayProtocol ?? localCandidate.protocol ?? null;
            network.candidateType = 'relay';
          }
        }
      }
    }

    // ── Step B: Build TrackIdentityMap ──
    const identityMap = new Map<string, TrackIdentity>();

    // Local tracks
    for (const pub of room.localParticipant.trackPublications.values()) {
      for (const mst of getPublishedMediaStreamTracks(pub.track)) {
        identityMap.set(mst.id, {
          source: mapSource(pub.source),
          direction: 'send',
          participantIdentity: null,
          participantName: null,
        });
      }
    }

    // Remote tracks
    for (const [, rp] of room.remoteParticipants) {
      const name = parseUsername(rp.identity);
      for (const pub of rp.trackPublications.values()) {
        const mst = pub.track?.mediaStreamTrack;
        if (mst) {
          identityMap.set(mst.id, {
            source: mapSource(pub.source),
            direction: 'recv',
            participantIdentity: rp.identity,
            participantName: name,
          });
        }
      }
    }

    // ── Step C & D: Per-sender and per-receiver stats ──
    const audioTracks: AudioTrackStat[] = [];
    const videoTracks: VideoTrackStat[] = [];
    let receivedDelta = 0;
    let lostDelta = 0;
    const seenKeys = new Set<string>();

    for (const pc of pcs) {
      // Process senders (outbound)
      for (const sender of pc.getSenders()) {
        if (!sender.track) continue;

        const identity = identityMap.get(sender.track.id);
        if (!identity) continue;

        let senderStats: RTCStatsReport;
        try {
          if (sender.track.kind === 'video' && !isRtpSenderActive(sender)) continue;
          senderStats = await sender.getStats();
        } catch {
          continue;
        }

        // Build per-sender codec map
        const senderCodecMap = new Map<string, string>();
        senderStats.forEach((report: any) => {
          if (report.type === 'codec') {
            senderCodecMap.set(report.id, report.mimeType?.split('/')[1] ?? report.mimeType ?? '');
          }
        });

        senderStats.forEach((report: any) => {
          if (report.type !== 'outbound-rtp' || report.active === false) return;

          const kind = reportKind(report);
          if (!kind) return;

          const ssrcKey = `out-${report.ssrc}`;
          if (seenKeys.has(ssrcKey)) return;
          seenKeys.add(ssrcKey);

          const prevEntry = prev.get(ssrcKey);
          const deltaMs = prevEntry ? now - prevEntry.timestamp : 0;
          const deltaSeconds = deltaMs / 1000;

          // Delta bitrate
          let bitrate = 0;
          if (prevEntry && deltaMs > 0) {
            bitrate = (Math.max(0, report.bytesSent - prevEntry.bytes) * 8) / deltaMs; // kbps
          }

          // Codec: try sender-scoped first, then global fallback
          let codec: string | null = null;
          if (report.codecId) {
            codec = senderCodecMap.get(report.codecId) ?? globalCodecMap.get(report.codecId) ?? null;
          }

          if (kind === 'audio') {
            prev.set(ssrcKey, {
              bytes: report.bytesSent,
              frames: 0,
              timestamp: now,
              packetsRecv: 0,
              packetsLost: 0,
              qpSum: 0,
              nackCount: report.nackCount ?? 0,
              pliCount: report.pliCount ?? 0,
              freezeCount: 0,
              codecSeconds: 0,
              framesDropped: 0,
            });

            if (bitrate > 0) {
              audioTracks.push({
                key: ssrcKey,
                direction: 'send',
                source: identity.source,
                participantIdentity: null,
                participantName: null,
                bitrate,
                codec,
                packetLoss: null,
                jitter: null,
              });
            }
          }

          if (kind === 'video') {
            const framesEncoded = report.framesEncoded ?? 0;
            const prevFrames = prevEntry?.frames ?? 0;
            const deltaFrames = framesEncoded - prevFrames;
            const fps = (prevEntry && deltaSeconds > 0 && deltaFrames >= 0) ? Math.round(deltaFrames / deltaSeconds) : null;
            const qpSum = report.qpSum ?? 0;
            const nackCount = report.nackCount ?? 0;
            const pliCount = report.pliCount ?? 0;

            let width: number | null = report.frameWidth > 0 ? report.frameWidth : null;
            let height: number | null = report.frameHeight > 0 ? report.frameHeight : null;

            // Safari fallback: resolution from MediaStreamTrack.getSettings()
            const senderTrack = sender.track;
            if (width === null && senderTrack && senderTrack.readyState === 'live') {
              const settings = senderTrack.getSettings();
              if (settings.width && settings.height) {
                width = settings.width;
                height = settings.height;
              }
            }

            prev.set(ssrcKey, {
              bytes: report.bytesSent,
              frames: framesEncoded,
              timestamp: now,
              packetsRecv: 0,
              packetsLost: 0,
              qpSum,
              nackCount,
              pliCount,
              freezeCount: 0,
              codecSeconds: report.totalEncodeTime ?? 0,
              framesDropped: 0,
            });

            if (bitrate > 0 || (width !== null && height !== null)) {
              videoTracks.push({
                key: ssrcKey,
                direction: 'send',
                source: identity.source,
                participantIdentity: null,
                participantName: null,
                bitrate,
                codec,
                encoderImpl: report.encoderImplementation ?? null,
                decoderImpl: null,
                powerEfficient: report.powerEfficientEncoder ?? null,
                codecTimeMs: averageCodecTimeMs(report.totalEncodeTime, report.framesEncoded, prevEntry),
                width,
                height,
                fps,
                qualityLimitation: report.qualityLimitationReason ?? null,
                simulcastLayer: null,
                packetLoss: null,
                jitter: null,
                qpSumDelta: prevEntry && report.qpSum != null ? qpSum - prevEntry.qpSum : null,
                nackCountDelta: prevEntry ? nackCount - prevEntry.nackCount : null,
                pliCountDelta: prevEntry ? pliCount - prevEntry.pliCount : null,
                freezeCountDelta: null,
                framesDroppedDelta: null,
              });
            }
          }
        });
      }

      // Process receivers (inbound)
      for (const receiver of pc.getReceivers()) {
        if (!receiver.track) continue;

        const identity = identityMap.get(receiver.track.id);
        if (!identity) continue;

        let receiverStats: RTCStatsReport;
        try {
          receiverStats = await receiver.getStats();
        } catch {
          continue;
        }

        // Build per-receiver codec map
        const recvCodecMap = new Map<string, string>();
        receiverStats.forEach((report: any) => {
          if (report.type === 'codec') {
            recvCodecMap.set(report.id, report.mimeType?.split('/')[1] ?? report.mimeType ?? '');
          }
        });

        receiverStats.forEach((report: any) => {
          if (report.type !== 'inbound-rtp') return;

          const kind = reportKind(report);
          if (!kind) return;

          const ssrcKey = `in-${report.ssrc}`;
          if (seenKeys.has(ssrcKey)) return;
          seenKeys.add(ssrcKey);

          const prevEntry = prev.get(ssrcKey);
          const deltaMs = prevEntry ? now - prevEntry.timestamp : 0;
          const deltaSeconds = deltaMs / 1000;

          // Delta bitrate
          let bitrate = 0;
          if (prevEntry && deltaMs > 0) {
            bitrate = (Math.max(0, report.bytesReceived - prevEntry.bytes) * 8) / deltaMs; // kbps
          }

          // Packet loss
          const packetsRecv = report.packetsReceived ?? 0;
          const packetsLost = report.packetsLost ?? 0;

          let perTrackLoss: number | null = null;
          if (prevEntry) {
            // Late and duplicated packets can take the lost count back down.
            const deltaRecv = Math.max(0, packetsRecv - prevEntry.packetsRecv);
            const deltaLost = Math.max(0, packetsLost - prevEntry.packetsLost);
            const deltaTotal = deltaRecv + deltaLost;
            receivedDelta += deltaRecv;
            lostDelta += deltaLost;
            if (deltaTotal > 0) {
              perTrackLoss = (deltaLost / deltaTotal) * 100;
            }
          }

          // Jitter
          const jitter = report.jitter != null ? Math.round(report.jitter * 1000) : null;

          // Codec
          let codec: string | null = null;
          if (report.codecId) {
            codec = recvCodecMap.get(report.codecId) ?? globalCodecMap.get(report.codecId) ?? null;
          }

          if (kind === 'audio') {
            prev.set(ssrcKey, {
              bytes: report.bytesReceived,
              frames: 0,
              timestamp: now,
              packetsRecv: packetsRecv,
              packetsLost: packetsLost,
              qpSum: 0,
              nackCount: report.nackCount ?? 0,
              pliCount: report.pliCount ?? 0,
              freezeCount: 0,
              codecSeconds: 0,
              framesDropped: 0,
            });

            // Set network jitter from first inbound audio
            if (network.jitter === null && jitter !== null) {
              network.jitter = jitter;
            }

            if (bitrate > 0) {
              audioTracks.push({
                key: ssrcKey,
                direction: 'recv',
                source: identity.source,
                participantIdentity: identity.participantIdentity,
                participantName: identity.participantName,
                bitrate,
                codec,
                packetLoss: perTrackLoss,
                jitter,
              });
            }
          }

          if (kind === 'video') {
            const framesDecoded = report.framesDecoded ?? 0;
            const prevFrames = prevEntry?.frames ?? 0;
            const deltaFrames = framesDecoded - prevFrames;
            const fps = (prevEntry && deltaSeconds > 0 && deltaFrames >= 0) ? Math.round(deltaFrames / deltaSeconds) : null;
            const qpSum = report.qpSum ?? 0;
            const nackCount = report.nackCount ?? 0;
            const pliCount = report.pliCount ?? 0;
            const freezeCount = report.freezeCount ?? 0;

            const width: number | null = report.frameWidth > 0 ? report.frameWidth : null;
            const height: number | null = report.frameHeight > 0 ? report.frameHeight : null;

            prev.set(ssrcKey, {
              bytes: report.bytesReceived,
              frames: framesDecoded,
              timestamp: now,
              packetsRecv: packetsRecv,
              packetsLost: packetsLost,
              qpSum,
              nackCount,
              pliCount,
              freezeCount,
              codecSeconds: report.totalDecodeTime ?? 0,
              framesDropped: report.framesDropped ?? 0,
            });

            if (bitrate > 0 || (width !== null && height !== null)) {
              videoTracks.push({
                key: ssrcKey,
                direction: 'recv',
                source: identity.source,
                participantIdentity: identity.participantIdentity,
                participantName: identity.participantName,
                bitrate,
                codec,
                encoderImpl: null,
                decoderImpl: report.decoderImplementation ?? null,
                powerEfficient: report.powerEfficientDecoder ?? null,
                codecTimeMs: averageCodecTimeMs(report.totalDecodeTime, report.framesDecoded, prevEntry),
                width,
                height,
                fps,
                qualityLimitation: null,
                simulcastLayer: inferSimulcastLayer(width, height),
                packetLoss: perTrackLoss,
                jitter,
                qpSumDelta: prevEntry && report.qpSum != null ? qpSum - prevEntry.qpSum : null,
                nackCountDelta: prevEntry ? nackCount - prevEntry.nackCount : null,
                pliCountDelta: prevEntry ? pliCount - prevEntry.pliCount : null,
                freezeCountDelta: prevEntry ? freezeCount - prevEntry.freezeCount : null,
                framesDroppedDelta: counterDelta(report.framesDropped, prevEntry?.framesDropped),
              });
            }
          }
        });
      }
    }

    // ── Step E: Aggregate packet loss ──
    const totalDelta = receivedDelta + lostDelta;
    if (totalDelta > 0) {
      network.packetLoss = (lostDelta / totalDelta) * 100;
    }

    // ── Step F: Filter a dynacast-paused simulcast backup codec track ──
    const filteredVideoTracks = videoTracks.filter((track) => {
      if (track.direction !== 'send' || track.bitrate > 0) return true;
      const hasActiveSibling = videoTracks.some(
        (other) =>
          other !== track &&
          other.direction === 'send' &&
          other.source === track.source &&
          other.bitrate > 0,
      );
      return !hasActiveSibling;
    });

    // ── Step G: Cleanup stale prevSample entries ──
    for (const key of prev.keys()) {
      if (!seenKeys.has(key)) {
        prev.delete(key);
      }
    }

    publish({ network, audioTracks, videoTracks: filteredVideoTracks });
  };

  // The next poll waits for this one. On a busy computer getStats can take
  // longer than the period, and an interval would pile the reads up.
  const run = async () => {
    try {
      await poll();
    } catch (error) {
      console.warn('[TrackStats] Could not read connection stats:', error);
    }
    if (!stopped) timer = setTimeout(() => { void run(); }, 2000);
  };
  void run();
  return () => {
    stopped = true;
    clearTimeout(timer);
  };
}

const listeners = new Set<(snapshot: TrackStatsSnapshot | null) => void>();
let latest: TrackStatsSnapshot | null = null;
let stopPolling: (() => void) | null = null;

/**
 * Every reader shares one poller: a full PeerConnection scan costs the same
 * however many surfaces show it, and none of them pays for it once all are
 * gone. A late reader starts from the last snapshot.
 */
export function subscribeTrackStats(listener: (snapshot: TrackStatsSnapshot | null) => void): () => void {
  listeners.add(listener);
  if (latest) listener(latest);
  stopPolling ??= pollTrackStats((snapshot) => {
    latest = snapshot;
    for (const notify of [...listeners]) notify(snapshot);
  });
  return () => {
    listeners.delete(listener);
    if (listeners.size > 0) return;
    stopPolling?.();
    stopPolling = null;
    latest = null;
  };
}

// ── Hook ──

export function useTrackStats(enabled: boolean): TrackStatsSnapshot | null {
  const [snapshot, setSnapshot] = useState<TrackStatsSnapshot | null>(null);

  useEffect(() => {
    if (!enabled) {
      setSnapshot(null);
      return;
    }
    return subscribeTrackStats(setSnapshot);
  }, [enabled]);

  return snapshot;
}
