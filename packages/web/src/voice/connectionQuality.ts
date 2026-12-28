import type { VoiceConnectionQuality } from '../stores/voiceStore';
import type { ConnectionSample } from '../utils/connectionSample';

/** What somebody would say of a call over a connection like this. */
const EXCELLENT = { rttMs: 120, lossPercent: 1 };
const GOOD = { rttMs: 250, lossPercent: 4 };

export function rateConnection({ rttMs, lossPercent }: Pick<ConnectionSample, 'rttMs' | 'lossPercent'>): VoiceConnectionQuality {
  if (rttMs === null) {
    return 'unknown';
  }
  const isWithin = (limit: typeof GOOD) => rttMs <= limit.rttMs && (lossPercent ?? 0) <= limit.lossPercent;
  if (isWithin(EXCELLENT)) {
    return 'excellent';
  }
  return isWithin(GOOD) ? 'good' : 'poor';
}
