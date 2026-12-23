import { create } from 'zustand';
import { persist } from 'zustand/middleware';

/** `auto` follows the operating system, and is the default. */
export const THEME_PREFERENCES = ['auto', 'light', 'dark'] as const;
export type ThemePreference = (typeof THEME_PREFERENCES)[number];
export type Theme = 'light' | 'dark';

export function normalizeThemePreference(value: unknown): ThemePreference {
  return THEME_PREFERENCES.find((preference) => preference === value) ?? 'auto';
}

interface ThemeState {
  preference: ThemePreference;
  /** What the system asks for; `platform/theme.ts` keeps it current. */
  system: Theme;
  setPreference: (preference: ThemePreference) => void;
  setSystem: (system: Theme) => void;
}

export const useThemeStore = create<ThemeState>()(persist(
  (set) => ({
    preference: 'auto',
    system: 'dark',
    setPreference: (preference) => set({ preference: normalizeThemePreference(preference) }),
    setSystem: (system) => set({ system }),
  }),
  {
    name: 'backspace-theme',
    partialize: (state) => ({ preference: state.preference }),
    merge: (stored, current) => ({
      ...current,
      preference: normalizeThemePreference((stored as Partial<ThemeState> | undefined)?.preference),
    }),
  },
));

export function resolveTheme(state: Pick<ThemeState, 'preference' | 'system'>): Theme {
  return state.preference === 'auto' ? state.system : state.preference;
}

/** The theme on screen, `auto` already resolved. */
export function useTheme(): Theme {
  return useThemeStore(resolveTheme);
}
