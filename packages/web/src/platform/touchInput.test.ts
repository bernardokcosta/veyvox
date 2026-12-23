import { afterEach, expect, it, vi } from 'vitest';
import { initializeTouchInput, isTouchFirst } from './touchInput';

const ANDROID = 'Mozilla/5.0 (Linux; Android 14; SM-X710) AppleWebKit/537.36';
const WINDOWS = 'Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36';

function device({ coarse, agent, touchPoints }: { coarse: boolean; agent: string; touchPoints: number }) {
  const state = { coarse, listener: undefined as (() => void) | undefined };
  vi.stubGlobal('matchMedia', () => ({
    get matches() { return state.coarse; },
    addEventListener: (_type: string, listener: () => void) => { state.listener = listener; },
    removeEventListener: () => { state.listener = undefined; },
  }));
  vi.spyOn(navigator, 'userAgent', 'get').mockReturnValue(agent);
  Object.defineProperty(navigator, 'maxTouchPoints', { configurable: true, value: touchPoints });
  return state;
}

afterEach(() => {
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
  Reflect.deleteProperty(navigator, 'maxTouchPoints');
  document.documentElement.removeAttribute('data-touch');
});

it.each([
  ['a phone or an iPad', { coarse: true, agent: 'iPad', touchPoints: 5 }, true],
  ['an Android tablet with a stylus', { coarse: false, agent: ANDROID, touchPoints: 10 }, true],
  ['a laptop with a touchscreen', { coarse: false, agent: WINDOWS, touchPoints: 10 }, false],
  ['a desktop', { coarse: false, agent: WINDOWS, touchPoints: 0 }, false],
])('tells %s', (_name, input, expected) => {
  device(input);
  expect(isTouchFirst()).toBe(expected);
});

it('keeps data-touch on the root while the main pointer changes', () => {
  const state = device({ coarse: true, agent: 'iPad', touchPoints: 5 });
  const stop = initializeTouchInput();
  expect(document.documentElement.hasAttribute('data-touch')).toBe(true);
  state.coarse = false;
  state.listener?.();
  expect(document.documentElement.hasAttribute('data-touch')).toBe(false);
  stop();
  expect(state.listener).toBeUndefined();
});
