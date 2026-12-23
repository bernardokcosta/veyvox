import { afterEach, describe, expect, it, vi } from 'vitest';
import {
  hasWindowAttention,
  isChannelInView,
  isChannelOnScreen,
  showChannelOnScreen,
  trackWindowAttention,
} from './windowAttention';

afterEach(() => {
  vi.restoreAllMocks();
});

describe('showChannelOnScreen', () => {
  it('keeps a channel on screen while any of its lists is mounted', () => {
    const main = showChannelOnScreen('c1');
    const voiceChat = showChannelOnScreen('c1');
    main();
    expect(isChannelOnScreen('c1')).toBe(true);
    voiceChat();
    expect(isChannelOnScreen('c1')).toBe(false);
  });

  it('ignores a second withdrawal of the same list', () => {
    const first = showChannelOnScreen('c2');
    const second = showChannelOnScreen('c2');
    first();
    first();
    expect(isChannelOnScreen('c2')).toBe(true);
    second();
    expect(isChannelOnScreen('c2')).toBe(false);
  });
});

describe('trackWindowAttention', () => {
  it('asks the document while nothing tracks', () => {
    const hasFocus = vi.spyOn(document, 'hasFocus').mockReturnValue(true);
    expect(hasWindowAttention()).toBe(true);
    hasFocus.mockReturnValue(false);
    expect(hasWindowAttention()).toBe(false);
  });

  it('follows focus and blur while tracked, and stops listening when the last tracker stops', () => {
    const hasFocus = vi.spyOn(document, 'hasFocus').mockReturnValue(true);
    const stopA = trackWindowAttention();
    const stopB = trackWindowAttention();
    expect(hasWindowAttention()).toBe(true);
    hasFocus.mockReturnValue(false);
    window.dispatchEvent(new Event('blur'));
    expect(hasWindowAttention()).toBe(false);
    window.dispatchEvent(new Event('focus'));
    expect(hasWindowAttention()).toBe(true);
    stopA();
    stopA();
    window.dispatchEvent(new Event('blur'));
    expect(hasWindowAttention()).toBe(false);
    hasFocus.mockReturnValue(true);
    stopB();
    // Untracked: the document answers again, not the last flag.
    expect(hasWindowAttention()).toBe(true);
  });

  it('keeps attention when a game iframe takes the focus inside the page', () => {
    vi.spyOn(document, 'hasFocus').mockReturnValue(true);
    const stop = trackWindowAttention();
    window.dispatchEvent(new Event('blur'));
    expect(hasWindowAttention()).toBe(true);
    stop();
  });

  it('follows the desktop bridge focus channel', () => {
    let send: ((focused: boolean) => void) | undefined;
    window.backspace = {
      onWindowFocusChange: vi.fn((callback: (focused: boolean) => void) => { send = callback; }),
    } as unknown as NonNullable<Window['backspace']>;
    vi.spyOn(document, 'hasFocus').mockReturnValue(true);
    const stop = trackWindowAttention();
    send?.(false);
    expect(hasWindowAttention()).toBe(false);
    send?.(true);
    expect(hasWindowAttention()).toBe(true);
    stop();
    delete window.backspace;
  });
});

describe('isChannelInView', () => {
  it('needs both the list on screen and the window attention', () => {
    const hasFocus = vi.spyOn(document, 'hasFocus').mockReturnValue(true);
    expect(isChannelInView('c3')).toBe(false);
    const withdraw = showChannelOnScreen('c3');
    expect(isChannelInView('c3')).toBe(true);
    hasFocus.mockReturnValue(false);
    expect(isChannelInView('c3')).toBe(false);
    withdraw();
  });
});
