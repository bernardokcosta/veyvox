import { resolveTheme, useThemeStore, type Theme } from '../stores/themeStore';
import { onAndroidSystemTheme, reportAndroidTheme, subscribeAndroidHost } from './androidHost';

/** `--bg-base` of each theme: the browser's toolbar and the desktop title bar take it. */
export const THEME_COLORS: Record<Theme, string> = { dark: '#0b0b10', light: '#ececf3' };

/** The last system theme the Android shell reported, for `public/theme-init.js`. */
export const SYSTEM_THEME_KEY = 'backspace-system-theme';

function storedSystemTheme(): Theme | null {
  try {
    const value = localStorage.getItem(SYSTEM_THEME_KEY);
    return value === 'light' || value === 'dark' ? value : null;
  } catch {
    return null;
  }
}

function applyTheme(theme: Theme): void {
  const root = document.documentElement;
  root.dataset.theme = theme;
  document.querySelector('meta[name="color-scheme"]')?.setAttribute('content', theme);
  // The desktop shell recolours its window controls from this tag too.
  document.querySelector('meta[name="theme-color"]')?.setAttribute('content', THEME_COLORS[theme]);
  reportAndroidTheme(theme);
}

/** Apply before React mounts, so the theme also covers login and portals. */
export function initializeTheme(): () => void {
  const { setSystem } = useThemeStore.getState();
  const query = typeof window.matchMedia === 'function' ? window.matchMedia('(prefers-color-scheme: light)') : null;
  // Inside the Android app the shell knows the system theme and the WebView does not.
  let shell = storedSystemTheme();
  const readSystem = () => setSystem(shell ?? (query?.matches ? 'light' : 'dark'));
  const apply = () => applyTheme(resolveTheme(useThemeStore.getState()));

  readSystem();
  apply();
  const unsubscribe = useThemeStore.subscribe(apply);
  // `addEventListener` on a media query is missing before Safari 14.
  query?.addEventListener?.('change', readSystem);
  const stopSystem = onAndroidSystemTheme((theme) => {
    shell = theme;
    try { localStorage.setItem(SYSTEM_THEME_KEY, theme); } catch { /* Applied for this session. */ }
    readSystem();
  });
  // The shell connects after the first paint, and again after a reload.
  const stopHost = subscribeAndroidHost(apply);
  return () => {
    unsubscribe();
    query?.removeEventListener?.('change', readSystem);
    stopSystem();
    stopHost();
  };
}
