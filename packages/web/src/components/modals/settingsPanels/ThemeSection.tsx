import { useTranslation } from 'react-i18next';
import { THEME_PREFERENCES, useThemeStore, type ThemePreference } from '../../../stores/themeStore';

const ICONS: Record<ThemePreference, string> = {
  auto: 'M4 5h16v11H4V5zm5 15h6m-3-4v4',
  light: 'M12 8a4 4 0 100 8 4 4 0 000-8zm0-5v2m0 14v2M3 12h2m14 0h2M5.6 5.6L7 7m10 10l1.4 1.4m0-12.8L17 7M7 17l-1.4 1.4',
  dark: 'M20 14.5A8.5 8.5 0 019.5 4 8.5 8.5 0 1020 14.5z',
};

/** Automatic follows the operating system, also while the app is open. */
export function ThemeSection() {
  const { t } = useTranslation('settings');
  const preference = useThemeStore((state) => state.preference);
  const setPreference = useThemeStore((state) => state.setPreference);
  const labels: Record<ThemePreference, string> = {
    auto: t('theme.auto'),
    light: t('theme.light'),
    dark: t('theme.dark'),
  };

  return (
    <fieldset className="min-w-0">
      <legend className="block text-[11px] font-semibold text-txt-tertiary uppercase tracking-wider mb-1.5">
        {t('theme.label')}
      </legend>
      <div className="rounded-lg bg-tint/[0.03] border border-tint/[0.04] p-3.5">
        <p id="theme-description" className="text-xs text-txt-tertiary mb-2">{t('theme.description')}</p>
        <div className="grid grid-cols-3 gap-2">
          {THEME_PREFERENCES.map((option) => (
            <label key={option} className="relative cursor-pointer">
              <input
                type="radio"
                name="theme"
                value={option}
                checked={preference === option}
                onChange={() => setPreference(option)}
                aria-describedby="theme-description"
                className="peer sr-only"
              />
              <span className="flex flex-col items-center justify-center gap-1.5 min-h-[64px] px-1 py-2 rounded-lg border border-tint/[0.08] text-center text-[13px] font-medium text-txt-secondary transition-colors hover:bg-interactive-hover peer-checked:border-accent-primary peer-checked:bg-accent-primary/10 peer-checked:text-txt-primary peer-focus-visible:ring-2 peer-focus-visible:ring-accent-primary/60">
                <svg className="w-5 h-5" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth={1.8} strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
                  <path d={ICONS[option]} />
                </svg>
                {labels[option]}
              </span>
            </label>
          ))}
        </div>
      </div>
    </fieldset>
  );
}
