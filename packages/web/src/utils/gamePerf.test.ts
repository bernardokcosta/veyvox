import { afterEach, expect, it, vi } from 'vitest';

afterEach(() => {
  localStorage.removeItem('veyvox-game-perf');
  delete (window as unknown as Record<string, unknown>).veyvoxGamePerf;
  vi.resetModules();
});

interface Perf { reset: () => void; report: () => { perMinute: Record<string, number>; samples: Record<string, unknown> } }
const exposed = () => (window as unknown as { veyvoxGamePerf?: Perf }).veyvoxGamePerf;

it('does nothing and exposes nothing unless switched on', async () => {
  vi.resetModules();
  const perf = await import('./gamePerf');
  const now = vi.spyOn(performance, 'now');
  perf.countWork('render');
  perf.recordSample('part', 1);
  expect(perf.timeWork('part', () => 7)).toBe(7);
  expect(now).not.toHaveBeenCalled();
  expect(perf.gamePerfEnabled).toBe(false);
  expect(exposed()).toBeUndefined();
});

it('counts and sums up when switched on', async () => {
  localStorage.setItem('veyvox-game-perf', '1');
  vi.resetModules();
  const perf = await import('./gamePerf');
  perf.countWork('render');
  for (let i = 1; i <= 100; i += 1) perf.recordSample('part', i);
  const report = exposed()!.report();
  expect(report.perMinute.render).toBeGreaterThan(0);
  expect(report.samples.part).toEqual({ count: 100, median: 51, p95: 96, p99: 100, max: 100 });
  exposed()!.reset();
  expect(exposed()!.report().samples).toEqual({});
});
