import { beforeEach, describe, expect, it, vi } from 'vitest';
import { NO_SAMPLE } from './connectionSample';
import type { CallMedia } from '../voice/callMedia';
import { setCallMedia } from '../voice/currentCall';
import { createShareUplinkGuard, holdShareBack, NO_LIMIT, stepShareLimit, type ShareLimit } from './shareUplink';

const { limit } = vi.hoisted(() => ({ limit: vi.fn<(bps: number | null) => Promise<boolean>>() }));
vi.mock('./screenShare', () => ({ limitScreenShareBitrate: limit }));

function read(state: ShareLimit, uploadKbps: number | null, videoKbps: number | null, times = 1): ShareLimit {
  for (let i = 0; i < times; i += 1) state = stepShareLimit(state, { uploadKbps, videoKbps });
  return state;
}

describe('stepShareLimit', () => {
  it('leaves a share alone that fits, and one that fills the upload for a moment', () => {
    expect(read(NO_LIMIT, 3000, 1700, 20).kbps).toBeNull();
    const once = read(NO_LIMIT, 1000, 950, 2);
    expect(read(read(once, 1000, 300), 1000, 950, 2).kbps).toBeNull();
  });

  it('leaves room beside a share that keeps filling the upload', () => {
    expect(read(NO_LIMIT, 1000, 950, 3).kbps).toBe(600);
    expect(read(NO_LIMIT, 200, 190, 3).kbps).toBe(300);
  });

  it('decides nothing without numbers', () => {
    expect(read(NO_LIMIT, null, 950, 5)).toBe(NO_LIMIT);
    expect(read(NO_LIMIT, 1000, null, 5)).toBe(NO_LIMIT);
  });

  it('finds the room of a connection that got better', () => {
    let state = read(NO_LIMIT, 1000, 950, 3);
    for (let i = 0; i < 12; i += 1) state = read(state, state.kbps! * 1.6, state.kbps!);
    expect(state.kbps).toBeGreaterThan(5000);
  });

  it('does not raise a limit the share does not use', () => {
    const state = read(NO_LIMIT, 1000, 950, 3);
    expect(read(state, 1000, 100, 100).kbps).toBe(600);
  });

  it('goes on down while the share still fills the upload, but gives each limit time to work', () => {
    const limited = read(NO_LIMIT, 1000, 950, 3);
    expect(read(limited, 1000, 900, 2).kbps).toBe(600);
    expect(read(limited, 1000, 900, 3).kbps).toBe(480);
    expect(read(limited, 1000, 900, 30).kbps).toBe(300);
  });

  it('waits longer after each raise that filled the upload again', () => {
    let state = read(NO_LIMIT, 1000, 950, 3);
    const waits: number[] = [];
    for (let round = 0; round < 6; round += 1) {
      let reads = 0;
      while (state.kbps === 600) { state = read(state, 1000, 600); reads += 1; }
      waits.push(reads);
      state = read(state, 1000, 900);
      expect(state.kbps).toBe(600);
    }
    expect(waits).toEqual([2, 16, 32, 64, 128, 128]);
  });
});

describe('createShareUplinkGuard', () => {
  const full = { ...NO_SAMPLE, uploadKbps: 1000, videoKbps: 950 };
  const settle = () => new Promise((resolve) => { setTimeout(resolve); });
  beforeEach(() => { limit.mockReset().mockResolvedValue(true); });

  it('limits the share, and frees it when the game is over', async () => {
    const guard = createShareUplinkGuard();
    for (let i = 0; i < 3; i += 1) guard.update(full);
    await settle();
    expect(limit.mock.calls).toEqual([[600_000]]);
    guard.stop();
    expect(limit).toHaveBeenLastCalledWith(null);
  });

  it('asks again when the encoder did not take the limit', async () => {
    limit.mockResolvedValueOnce(false);
    const guard = createShareUplinkGuard();
    for (let i = 0; i < 3; i += 1) guard.update(full);
    await settle();
    guard.update(full);
    await settle();
    expect(limit.mock.calls).toEqual([[600_000], [600_000]]);
  });
});

describe('holdShareBack', () => {
  it('reads the call every second until it ends', async () => {
    vi.useFakeTimers();
    limit.mockReset().mockResolvedValue(true);
    const connectionStats = vi.fn(async () => []);
    setCallMedia({ connectionStats } as unknown as CallMedia);

    const free = holdShareBack();
    await vi.advanceTimersByTimeAsync(3_000);
    expect(connectionStats).toHaveBeenCalledTimes(3);

    free();
    await vi.advanceTimersByTimeAsync(3_000);
    expect(connectionStats).toHaveBeenCalledTimes(3);
    expect(limit).toHaveBeenLastCalledWith(null);
    setCallMedia(null);
    vi.useRealTimers();
  });
});
