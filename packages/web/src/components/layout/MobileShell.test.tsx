import { describe, it, expect, vi, afterEach } from 'vitest';
vi.mock('../../audio/AudioManager', () => ({ AudioManager: { getInstance: vi.fn(() => ({ setOutputDevice: vi.fn(), setVolume: vi.fn() })) } }));
import { isStandalonePwa, mobileScreenMap } from './MobileShell';

const originalMatchMedia = window.matchMedia;

afterEach(() => {
  vi.restoreAllMocks();
  Object.defineProperty(window, 'matchMedia', { value: originalMatchMedia, writable: true, configurable: true });
  delete (window.navigator as { standalone?: boolean }).standalone;
});

describe('MobileShell retained screens', () => {
  it.each(['backspace', 'explore', 'settings-instance-telemetry'])('does not register the removed %s screen', (screen) => {
    expect(mobileScreenMap).not.toHaveProperty(screen);
  });
  it.each(['friends', 'channel-chat', 'settings', 'settings-desktop', 'settings-instance-updates'])('keeps %s', (screen) => {
    expect(mobileScreenMap[screen]).toBeTypeOf('function');
  });
});

describe('MobileShell standalone PWA detection', () => {
  it('returns false in a standard browser session', () => {
    Object.defineProperty(window, 'matchMedia', {
      value: vi.fn().mockReturnValue({ matches: false }),
      writable: true,
      configurable: true,
    });
    expect(isStandalonePwa()).toBe(false);
  });

  it('returns true when navigator.standalone is true (iOS Add to Home Screen)', () => {
    (window.navigator as { standalone?: boolean }).standalone = true;
    expect(isStandalonePwa()).toBe(true);
  });

  it('returns true when display-mode: standalone matches', () => {
    Object.defineProperty(window, 'matchMedia', {
      value: vi.fn((query: string) => ({ matches: query === '(display-mode: standalone)' })),
      writable: true,
      configurable: true,
    });
    expect(isStandalonePwa()).toBe(true);
  });
});
