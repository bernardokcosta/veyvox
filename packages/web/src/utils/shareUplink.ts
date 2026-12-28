import { getCallMedia } from '../voice/currentCall';
import { createConnectionSampler, type ConnectionSample } from './connectionSample';
import { limitScreenShareBitrate } from './screenShare';

const READ_EVERY_MS = 1_000;

/** The video sends about all the browser believes the upload can carry. */
const FILLED = 0.85;
/** Consecutive reads of it before stepping in: a scene change fills it for a moment too. */
const FILLED_READS = 3;
/** What is left to the share, so that a game's packets and voice do not queue behind it. */
const SHARE_OF_UPLOAD = 0.6;
const MIN_KBPS = 300;
/** A limit that still fills the upload goes on down: a second layer or codec comes on top of it. */
const LOWER = 0.8;
/** The browser's estimate only grows with what is sent, so finding more room takes trying. */
const RAISE = 1.5;
const RAISE_AFTER_READS = 2;
/** The wait after a raise that filled the upload again; each further one doubles it. */
const FAILED_RAISE_AFTER_READS = 16;
const MAX_RAISE_AFTER_READS = 128;
/** A raise has to hold this long to count as good. */
const FAILED_RAISE_READS = 8;

export interface ShareLimit {
  /** Null while the share is free. */
  kbps: number | null;
  filledReads: number;
  calmReads: number;
  raiseAfter: number;
  /** Reads since the last raise; null when there was none to judge. */
  sinceRaise: number | null;
}

export const NO_LIMIT: ShareLimit = {
  kbps: null, filledReads: 0, calmReads: 0, raiseAfter: RAISE_AFTER_READS, sinceRaise: null,
};

/** One read's decision. Pure, so the rules are testable without WebRTC. */
export function stepShareLimit(state: ShareLimit, { uploadKbps, videoKbps }: Pick<ConnectionSample, 'uploadKbps' | 'videoKbps'>): ShareLimit {
  if (uploadKbps === null || videoKbps === null) return state;
  const sinceRaise = state.sinceRaise === null || state.sinceRaise >= FAILED_RAISE_READS ? null : state.sinceRaise + 1;
  if (videoKbps >= uploadKbps * FILLED) {
    const filledReads = state.filledReads + 1;
    // A raise that was too much ends at once; a new limit first gets time to work.
    if (sinceRaise === null && filledReads < FILLED_READS) return { ...state, filledReads, sinceRaise };
    const ceiling = state.kbps === null ? Infinity : state.kbps * LOWER;
    return {
      kbps: Math.max(MIN_KBPS, Math.round(Math.min(uploadKbps * SHARE_OF_UPLOAD, ceiling))),
      filledReads: 0,
      calmReads: 0,
      raiseAfter: sinceRaise === null ? state.raiseAfter : Math.min(Math.max(state.raiseAfter * 2, FAILED_RAISE_AFTER_READS), MAX_RAISE_AFTER_READS),
      sinceRaise: null,
    };
  }
  // A share that does not even use its limit has nothing to gain from a higher one.
  if (state.kbps === null || videoKbps < state.kbps * 0.8) return { ...state, filledReads: 0, sinceRaise };
  const calmReads = state.calmReads + 1;
  if (calmReads < state.raiseAfter) return { ...state, filledReads: 0, calmReads, sinceRaise };
  return { ...state, kbps: Math.round(state.kbps * RAISE), filledReads: 0, calmReads: 0, sinceRaise: 0 };
}

export function createShareUplinkGuard(): {
  update: (sample: ConnectionSample) => void;
  stop: () => void;
} {
  let state = NO_LIMIT;
  let busy = false;
  return {
    update(sample) {
      if (busy) return;
      const next = stepShareLimit(state, sample);
      if (next.kbps === state.kbps) {
        state = next;
        return;
      }
      busy = true;
      void limitScreenShareBitrate(next.kbps === null ? null : next.kbps * 1000).then((applied) => {
        // Stopped meanwhile, or not taken by the encoder: the next read decides anew.
        if (busy && applied) state = next;
        busy = false;
      });
    },
    stop() {
      state = NO_LIMIT;
      busy = false;
      void limitScreenShareBitrate(null);
    },
  };
}

/**
 * Keeps this person's screen share from filling their upload while a game talks to
 * the server. Left alone the share takes all there is, and every packet of the game
 * then waits in the router behind it. Returns what ends it.
 */
export function holdShareBack(): () => void {
  const guard = createShareUplinkGuard();
  const sample = createConnectionSampler();
  let isOver = false;
  const timer = setInterval(() => {
    const media = getCallMedia();
    if (!media) {
      return;
    }
    void sample(media).then((measured) => {
      if (!isOver) {
        guard.update(measured);
      }
    });
  }, READ_EVERY_MS);

  return () => {
    isOver = true;
    clearInterval(timer);
    guard.stop();
  };
}
