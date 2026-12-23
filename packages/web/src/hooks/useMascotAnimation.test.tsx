import { act, render } from '@testing-library/react';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { Mascot } from '../components/ui/Mascot';

/** An engine that cannot animate `ry`: the eyes blink with `transform` instead. */
const animate = vi.fn<(keyframes: Keyframe[]) => object>(() => ({ playState: 'pending', cancel: vi.fn(), finished: Promise.resolve() }));

beforeEach(() => {
  vi.useFakeTimers();
  // Picks the first idle action, a blink.
  vi.spyOn(Math, 'random').mockReturnValue(0);
  Object.defineProperty(Element.prototype, 'animate', { configurable: true, value: animate });
});
afterEach(() => {
  vi.useRealTimers();
  vi.restoreAllMocks();
  Reflect.deleteProperty(Element.prototype, 'animate');
});

it('never draws an eye larger than it is', async () => {
  render(<Mascot state="idle" />);
  await act(async () => { await vi.advanceTimersByTimeAsync(20_000); });
  const scales = animate.mock.calls.flatMap(([keyframes]) => keyframes)
    .flatMap((frame) => /^scaleY\((.+)\)$/.exec(String(frame.transform))?.[1] ?? [])
    .map(Number);
  expect(Math.min(...scales)).toBeLessThan(0.2);
  expect(Math.max(...scales)).toBe(1);
});
