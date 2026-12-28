import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { ShareWatchers } from './shareWatchers';

let shown: string[][];
let watchers: ShareWatchers;
beforeEach(() => {
  vi.useFakeTimers();
  shown = [];
  watchers = new ShareWatchers((userIds) => shown.push([...userIds]));
});
afterEach(() => { vi.useRealTimers(); });

it('shows somebody at once and lets them go after a moment', () => {
  watchers.update('screen', ['ann']);
  watchers.update('screen', ['ann', 'bob']);
  watchers.update('screen', ['bob']);
  expect(shown).toEqual([['ann'], ['ann', 'bob']]);
  vi.advanceTimersByTime(2_000);
  expect(shown.at(-1)).toEqual(['bob']);
});

it('does not blink when somebody comes back, or the share is sent anew', () => {
  watchers.update('screen', ['ann']);
  watchers.update('screen', []);
  vi.advanceTimersByTime(1_000);
  watchers.update('screen', ['ann']);
  vi.advanceTimersByTime(10_000);
  expect(shown).toEqual([['ann']]);
});

it('counts somebody who only listens, and once who does both', () => {
  watchers.update('screen', ['ann']);
  watchers.update('screen_audio', ['ann', 'bob']);
  expect(shown.at(-1)).toEqual(['ann', 'bob']);
});

it('has nothing to do with the camera', () => {
  watchers.update('camera', ['ann']);
  expect(shown).toEqual([]);
});

it('is empty at once when the share ends', () => {
  watchers.update('screen', ['ann']);
  watchers.clear();
  expect(shown.at(-1)).toEqual([]);
  vi.advanceTimersByTime(10_000);
  expect(shown).toHaveLength(2);
});
