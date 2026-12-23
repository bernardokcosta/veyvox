import { describe, expect, it } from 'vitest';
import { INITIAL_GOVERNOR_STATE, stepGovernor, type GovernorState } from './screenShareGovernor';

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
