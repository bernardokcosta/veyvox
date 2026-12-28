import { describe, expect, it } from 'vitest';
import type { CallMedia } from '../voice/callMedia';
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

describe('what the governor listens to', () => {
  const report = (type: string, active: boolean, qualityLimitationReason: string) => ({ type, active, qualityLimitationReason });
  const media = (source: string, direction: string, ...reports: object[]) => ({
    statSources: () => [{ source, direction, getStats: async () => new Map(reports.map((entry, index) => [index, entry])) }],
  }) as unknown as CallMedia;

  it('hears any size of the share that is being encoded', async () => {
    expect(await isShareCpuLimited(media('screen', 'send', report('outbound-rtp', true, 'none'), report('outbound-rtp', true, 'cpu')))).toBe(true);
    expect(await isShareCpuLimited(media('screen', 'send', report('outbound-rtp', true, 'bandwidth')))).toBe(false);
  });

  it('says nothing while nobody watches, without a share, or about a share of somebody else', async () => {
    expect(await isShareCpuLimited(media('screen', 'send', report('outbound-rtp', false, 'cpu')))).toBeNull();
    expect(await isShareCpuLimited(media('camera', 'send', report('outbound-rtp', true, 'cpu')))).toBeNull();
    expect(await isShareCpuLimited(media('screen', 'receive', report('outbound-rtp', true, 'cpu')))).toBeNull();
  });

  it('survives a share that ends while it is read', async () => {
    const gone = { statSources: () => [{ source: 'screen', direction: 'send', getStats: () => Promise.reject(new Error('gone')) }] };
    expect(await isShareCpuLimited(gone as unknown as CallMedia)).toBeNull();
  });
});
