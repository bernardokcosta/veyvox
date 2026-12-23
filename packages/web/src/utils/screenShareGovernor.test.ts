import { describe, expect, it } from 'vitest';
import { Track, type Room } from 'livekit-client';
import { INITIAL_GOVERNOR_STATE, isShareCpuLimited, stepGovernor, type GovernorState } from './screenShareGovernor';

const POLL = 4_000;
function run(state: GovernorState, limited: boolean, polls: number, start: number, fps = 60) {
  let now = start;
  for (let i = 0; i < polls; i += 1) { state = stepGovernor(state, limited, fps, now); now += POLL; }
  return { state, now };
}

describe('screen share frame rate governor', () => {
  it('ignores a short spike and steps down on a sustained one', () => {
    let { state, now } = run(INITIAL_GOVERNOR_STATE, true, 2, 0);
    expect(state.cap).toBeNull();
    ({ state, now } = run(state, false, 1, now));
    ({ state, now } = run(state, true, 2, now));
    expect(state.cap).toBeNull();
    ({ state, now } = run(state, true, 1, now));
    expect(state.cap).toBe(30);
    expect(run(state, true, 3, now).state.cap).toBe(20);
    expect(run(state, true, 30, now).state.cap).toBe(20);
  });

  it('never caps at or above the chosen rate', () => {
    expect(run(INITIAL_GOVERNOR_STATE, true, 3, 0, 30).state.cap).toBe(20);
    expect(run(INITIAL_GOVERNOR_STATE, true, 30, 0, 15).state.cap).toBeNull();
  });

  it('goes back one step at a time and waits longer after a failed try', () => {
    let { state, now } = run(INITIAL_GOVERNOR_STATE, true, 6, 0);
    expect(state.cap).toBe(20);
    ({ state, now } = run(state, false, 16, now));
    expect(state.cap).toBe(30);
    ({ state, now } = run(state, true, 3, now));
    expect(state).toMatchObject({ cap: 20, recoveryMs: 120_000 });
    ({ state, now } = run(state, false, 16, now));
    expect(state.cap).toBe(20);
    expect(run(state, false, 15, now).state.cap).toBe(30);
  });
});

describe('which encoders the governor listens to', () => {
  const sender = (id: string, active: boolean, reason: string | Error) => ({
    track: { id },
    getParameters: () => ({ encodings: [{ active }] }),
    getStats: async () => {
      if (reason instanceof Error) throw reason;
      return new Map([['out', { type: 'outbound-rtp', active, qualityLimitationReason: reason }]]);
    },
  });
  /** A share published as `hevc` with a cloned `h264` fallback, plus an unrelated camera. */
  const room = (...senders: ReturnType<typeof sender>[]) => ({
    localParticipant: {
      getTrackPublication: (source: Track.Source) => (source === Track.Source.ScreenShare
        ? { track: { mediaStreamTrack: { id: 'hevc' }, simulcastCodecs: new Map([['h264', { mediaStreamTrack: { id: 'h264' } }]]) } }
        : undefined),
    },
    engine: { pcManager: { publisher: { pc: { getSenders: () => [sender('camera', true, 'cpu'), ...senders] } } } },
  }) as unknown as Room;

  it('hears the fallback encoder after a codec regression', async () => {
    expect(await isShareCpuLimited(room(sender('hevc', false, 'none'), sender('h264', true, 'cpu')))).toBe(true);
    expect(await isShareCpuLimited(room(sender('hevc', false, 'cpu'), sender('h264', true, 'none')))).toBe(false);
  });

  it('counts either encoder while both work, and survives one that cannot be read', async () => {
    expect(await isShareCpuLimited(room(sender('hevc', true, 'none'), sender('h264', true, 'cpu')))).toBe(true);
    expect(await isShareCpuLimited(room(sender('hevc', true, 'cpu'), sender('h264', true, 'bandwidth')))).toBe(true);
    expect(await isShareCpuLimited(room(sender('hevc', true, new Error('gone')), sender('h264', true, 'cpu')))).toBe(true);
  });

  it('says nothing without a readable sender', async () => {
    expect(await isShareCpuLimited(room())).toBeNull();
    expect(await isShareCpuLimited(room(sender('hevc', false, 'cpu')))).toBeNull();
    expect(await isShareCpuLimited(room(sender('hevc', true, new Error('gone'))))).toBeNull();
  });
});
