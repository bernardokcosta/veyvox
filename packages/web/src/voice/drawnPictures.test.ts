import { afterEach, expect, it, vi } from 'vitest';
import { drawnSize, followDrawn, onDrawnChange } from './drawnPictures';

let resize: () => void = () => {};
vi.stubGlobal('ResizeObserver', class {
  constructor(callback: () => void) { resize = callback; }
  observe() {}
  disconnect() {}
});
const stops: (() => void)[] = [];
afterEach(() => { stops.splice(0).forEach((stop) => stop()); });

function follow(size: { width: number; height: number }, userId = 'bob'): () => void {
  const element = document.createElement('video');
  element.getBoundingClientRect = () => size as DOMRect;
  const stop = followDrawn(element, userId, 'camera');
  stops.push(stop);
  return stop;
}

it('measures the longer side in device pixels, and follows it', () => {
  vi.stubGlobal('devicePixelRatio', 2);
  const size = { width: 100, height: 300 };
  const changed = vi.fn();
  stops.push(onDrawnChange(changed));
  follow(size);
  expect(drawnSize('bob', 'camera')).toBe(600);

  size.width = 500;
  resize();
  resize();
  expect(drawnSize('bob', 'camera')).toBe(1000);
  expect(changed).toHaveBeenCalledTimes(2);
  vi.stubGlobal('devicePixelRatio', 1);
});

it('knows the largest place, and none when all are gone', () => {
  const small = follow({ width: 100, height: 50 });
  const large = follow({ width: 800, height: 400 });
  expect(drawnSize('bob', 'camera')).toBe(800);
  large();
  expect(drawnSize('bob', 'camera')).toBe(100);
  small();
  expect(drawnSize('bob', 'camera')).toBeNull();
});

it('keeps people and pictures apart', () => {
  follow({ width: 800, height: 400 }, 'ann');
  expect(drawnSize('bob', 'camera')).toBeNull();
  expect(drawnSize('ann', 'screen')).toBeNull();
});
