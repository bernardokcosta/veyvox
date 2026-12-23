import { Track, type Room } from 'livekit-client';
import { getPublishedMediaStreamTracks, getPublisherPC, isRtpSenderActive } from './livekitInternals';

/**
 * Lowers the frame rate of the local screen share while this computer cannot
 * keep up with encoding it, and raises it again once it can.
 *
 * Chromium already reacts to an overloaded encoder, but by hunting: it drops
 * resolution, recovers, tries again and drops again, which viewers see as a
 * picture that keeps blurring and stalling, and which leaves the capture
 * running at full rate the whole time. Holding a lower rate for a while frees
 * the CPU and GPU for the game being shared and for the call's audio.
 */

const POLL_MS = 4_000;
/** Consecutive overloaded polls before stepping down: a loading screen is not a trend. */
const OVERLOADED_POLLS = 3;
/** Healthy time before trying the next rate up; doubles each time that fails. */
const RECOVERY_MS = 60_000;
const MAX_RECOVERY_MS = 15 * 60_000;
/** A step up that is overloaded again within this time counts as failed. */
const FAILED_RECOVERY_MS = 60_000;
export const FRAMERATE_STEPS = [30, 20] as const;

export interface GovernorState {
  /** Frame rate ceiling now in force; null while the user's own choice applies. */
  cap: number | null;
  overloadedPolls: number;
  healthySince: number | null;
  recoveryMs: number;
  raisedAt: number | null;
}

export const INITIAL_GOVERNOR_STATE: GovernorState = {
  cap: null, overloadedPolls: 0, healthySince: null, recoveryMs: RECOVERY_MS, raisedAt: null,
};

/** One poll's decision. Pure, so the timing rules are testable without WebRTC. */
export function stepGovernor(state: GovernorState, cpuLimited: boolean, configuredFps: number, now: number): GovernorState {
  const steps = FRAMERATE_STEPS.filter((fps) => fps < configuredFps);
  if (cpuLimited) {
    const overloadedPolls = state.overloadedPolls + 1;
    if (overloadedPolls < OVERLOADED_POLLS) return { ...state, overloadedPolls, healthySince: null };
    const next = steps.find((fps) => state.cap === null || fps < state.cap);
    if (next === undefined) return { ...state, overloadedPolls: 0, healthySince: null };
    const failedRecovery = state.raisedAt !== null && now - state.raisedAt < FAILED_RECOVERY_MS;
    return {
      cap: next, overloadedPolls: 0, healthySince: null, raisedAt: null,
      recoveryMs: failedRecovery ? Math.min(state.recoveryMs * 2, MAX_RECOVERY_MS) : state.recoveryMs,
    };
  }
  if (state.cap === null) return { ...state, overloadedPolls: 0 };
  const healthySince = state.healthySince ?? now;
  if (now - healthySince < state.recoveryMs) return { ...state, overloadedPolls: 0, healthySince };
  const index = steps.findIndex((fps) => fps === state.cap);
  return { ...state, cap: index > 0 ? steps[index - 1]! : null, overloadedPolls: 0, healthySince: null, raisedAt: now };
}

/**
 * Whether any encoder now working for the share is short of CPU. A fallback
 * codec encodes a cloned track through its own sender, and after a codec
 * regression it is the only one left working, so all of the share's senders
 * count. Null when none of them can be measured yet.
 */
export async function isShareCpuLimited(room: Room): Promise<boolean | null> {
  const publication = room.localParticipant.getTrackPublication(Track.Source.ScreenShare);
  const trackIds = new Set(getPublishedMediaStreamTracks(publication?.track).map((track) => track.id));
  if (trackIds.size === 0) return null;
  let limited: boolean | null = null;
  for (const sender of getPublisherPC(room)?.getSenders() ?? []) {
    if (!sender.track || !trackIds.has(sender.track.id)) continue;
    try {
      if (!isRtpSenderActive(sender)) continue;
      (await sender.getStats()).forEach((report: { type: string; active?: boolean; qualityLimitationReason?: string }) => {
        if (report.type !== 'outbound-rtp' || report.active === false) return;
        limited = limited === true || report.qualityLimitationReason === 'cpu';
      });
    } catch {
      // A sender removed mid-read says nothing about the ones still encoding.
    }
  }
  return limited;
}

export function startScreenShareGovernor(
  room: Room,
  configuredFps: () => number,
  onCapChange: (cap: number | null) => void,
): () => void {
  let state = INITIAL_GOVERNOR_STATE;
  let stopped = false;
  let timer: ReturnType<typeof setTimeout> | undefined;
  const poll = async (): Promise<void> => {
    try {
      const limited = await isShareCpuLimited(room);
      if (stopped) return;
      if (limited !== null) {
        const next = stepGovernor(state, limited, configuredFps(), Date.now());
        if (next.cap !== state.cap) {
          console.log('[ScreenShare] Encoder load changed the frame rate ceiling:', next.cap ?? 'none');
          onCapChange(next.cap);
        }
        state = next;
      }
    } catch {
      // Stats are advisory; the next poll reads them again.
    }
    // Rescheduled only after the read: a starved renderer must not queue polls.
    if (!stopped) timer = setTimeout(() => { void poll(); }, POLL_MS);
  };
  timer = setTimeout(() => { void poll(); }, POLL_MS);
  return () => {
    stopped = true;
    clearTimeout(timer);
    onCapChange(null);
  };
}
