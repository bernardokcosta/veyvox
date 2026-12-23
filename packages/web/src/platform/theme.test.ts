import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { useThemeStore } from '../stores/themeStore';
import { readableColor } from '../utils/readableColor';
import { installAndroidHost } from './androidHost';
import { initializeTheme, SYSTEM_THEME_KEY, THEME_COLORS } from './theme';

const root = document.documentElement;
const webRoot = join(import.meta.dirname, '../..');
const themeInit = readFileSync(join(webRoot, 'public/theme-init.js'), 'utf8');

let prefersLight = false;
let changed: (() => void) | undefined;
let stop: () => void = () => {};

function setSystem(light: boolean) {
  prefersLight = light;
  changed?.();
}

beforeEach(() => {
  localStorage.clear();
  document.head.innerHTML = '<meta name="theme-color" content=""><meta name="color-scheme" content="">';
  vi.stubGlobal('matchMedia', (query: string) => ({
    get matches() { return query === '(prefers-color-scheme: light)' && prefersLight; },
    addEventListener: (_type: string, listener: () => void) => { changed = listener; },
    removeEventListener: () => { changed = undefined; },
  }));
  prefersLight = false;
  useThemeStore.setState({ preference: 'auto', system: 'dark' });
});
afterEach(() => {
  stop();
  stop = () => {};
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
  document.head.innerHTML = '';
});

it('follows the system by default, also while the app is open', () => {
  prefersLight = true;
  stop = initializeTheme();
  expect(root.dataset.theme).toBe('light');
  setSystem(false);
  expect(root.dataset.theme).toBe('dark');
});

it('keeps the chosen theme whatever the system does', () => {
  stop = initializeTheme();
  useThemeStore.getState().setPreference('light');
  expect(root.dataset.theme).toBe('light');
  setSystem(true);
  setSystem(false);
  expect(root.dataset.theme).toBe('light');
  useThemeStore.getState().setPreference('auto');
  expect(root.dataset.theme).toBe('dark');
});

it('gives the browser toolbar and the desktop title bar the page background', () => {
  stop = initializeTheme();
  useThemeStore.getState().setPreference('light');
  expect(document.querySelector('meta[name="theme-color"]')?.getAttribute('content')).toBe(THEME_COLORS.light);
  expect(document.querySelector('meta[name="color-scheme"]')?.getAttribute('content')).toBe('light');

  const css = readFileSync(join(webRoot, 'src/styles/globals.css'), 'utf8');
  const bases = [...css.matchAll(/--bg-base:\s*(\d+) (\d+) (\d+)/g)]
    .map((match) => `#${match.slice(1).map((part) => Number(part).toString(16).padStart(2, '0')).join('')}`);
  expect(bases).toEqual(expect.arrayContaining(Object.values(THEME_COLORS)));
});

describe('the light palette', () => {
  const css = readFileSync(join(webRoot, 'src/styles/globals.css'), 'utf8');
  const block = /:root\[data-theme="light"\] \{([^}]*)\}/.exec(css)?.[1] ?? '';
  const tokens = new Map([...block.matchAll(/--([\w-]+):\s*(\d+) (\d+) (\d+);/g)]
    .map((match) => [match[1], match.slice(2).map(Number)]));
  const luminance = (channels: number[]) => {
    const [r = 0, g = 0, b = 0] = channels.map((channel) => {
      const value = channel / 255;
      return value <= 0.04045 ? value / 12.92 : ((value + 0.055) / 1.055) ** 2.4;
    });
    return 0.2126 * r + 0.7152 * g + 0.0722 * b;
  };
  const token = (name: string) => {
    const channels = tokens.get(name);
    if (!channels) throw new Error(`No light value for --${name}`);
    return luminance(channels);
  };
  const contrast = (a: number, b: number) => (Math.max(a, b) + 0.05) / (Math.min(a, b) + 0.05);

  it('keeps neighbouring surfaces apart, lightest in the conversation', () => {
    const steps = ['bg-base', 'bg-channel', 'bg-chat', 'bg-card'].map(token);
    for (let at = 1; at < steps.length; at += 1) {
      expect(steps[at]!).toBeGreaterThan(steps[at - 1]!);
      expect(contrast(steps[at]!, steps[at - 1]!)).toBeGreaterThanOrEqual(1.1);
    }
    expect(contrast(token('bg-elevated'), token('bg-channel'))).toBeGreaterThanOrEqual(1.15);
  });

  it.each([
    'text-primary', 'text-secondary', 'text-tertiary', 'text-category', 'text-message', 'text-link',
    'text-positive', 'text-warning', 'text-danger',
    'accent-mint', 'accent-peach', 'accent-lavender', 'accent-sky', 'accent-amber', 'accent-rose', 'accent-coral',
  ])('keeps --%s readable on every surface', (name) => {
    for (const surface of ['bg-base', 'bg-channel', 'bg-members', 'bg-chat', 'bg-card', 'bg-input']) {
      expect(contrast(token(name), token(surface)), surface).toBeGreaterThanOrEqual(4.5);
    }
  });

  it('darkens role colours enough for the member list', () => {
    const color = readableColor('#ffe066', 'light');
    const channels = [1, 3, 5].map((at) => parseInt(color.slice(at, at + 2), 16));
    expect(contrast(luminance(channels), token('bg-members'))).toBeGreaterThanOrEqual(4.5);
  });
});

it('takes the system theme from the Android shell, and tells it the one on screen', () => {
  vi.spyOn(navigator, 'userAgent', 'get').mockReturnValue('Mozilla/5.0 VeyvoxAndroid/1');
  const stopHost = installAndroidHost();
  stop = initializeTheme();
  const postMessage = vi.fn();
  const port = { postMessage, close: vi.fn(), onmessage: null } as unknown as MessagePort;
  const deliver = (message: unknown) => port.onmessage?.call(port, new MessageEvent('message', { data: JSON.stringify(message) }));
  window.dispatchEvent(new MessageEvent('message', { data: 'veyvox.android.host.v1', source: null, ports: [port] }));
  deliver({ type: 'ready', version: 1, apiLevel: 29 });
  expect(postMessage).toHaveBeenCalledWith(JSON.stringify({ type: 'theme', dark: true }));

  deliver({ type: 'system-theme', dark: false });
  expect(root.dataset.theme).toBe('light');
  expect(localStorage.getItem(SYSTEM_THEME_KEY)).toBe('light');
  expect(postMessage).toHaveBeenLastCalledWith(JSON.stringify({ type: 'theme', dark: false }));

  deliver({ type: 'system-theme', dark: 'yes' });
  expect(root.dataset.theme).toBe('light');
  stopHost();
});

it.each([
  ['auto', null], ['auto', 'light'], ['auto', 'dark'], ['light', 'dark'], ['dark', 'light'], ['sepia', null],
])('picks the same theme before the first paint: %s, shell %s', (preference, shell) => {
  for (const light of [true, false]) {
    prefersLight = light;
    localStorage.setItem('backspace-theme', JSON.stringify({ state: { preference }, version: 0 }));
    if (shell) localStorage.setItem(SYSTEM_THEME_KEY, shell);
    root.removeAttribute('data-theme');
    new Function(themeInit)();
    const early = root.dataset.theme;
    void useThemeStore.persist.rehydrate();
    stop();
    stop = initializeTheme();
    expect(early).toBe(root.dataset.theme);
  }
});

it('survives unreadable storage before the first paint', () => {
  localStorage.setItem('backspace-theme', '{');
  new Function(themeInit)();
  expect(root.dataset.theme).toBe('dark');
});
