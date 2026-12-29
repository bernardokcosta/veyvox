import plugin from 'tailwindcss/plugin.js';

/**
 * Android 10's first System WebView (Chromium 74) has neither flex `gap` nor
 * `aspect-ratio`. `platform/legacyEngine.ts` sets `data-flex-gap="off"` there;
 * the rules for it match nothing on a current engine.
 *
 * Tailwind writes nothing for `gap-[10px]` when two plugins answer to it, so its
 * own `gap` is off and this one writes both.
 */
const legacyEngine = plugin(({ matchUtilities, theme }) => {
  const off = 'html[data-flex-gap="off"]';
  const flowing = ':not(.absolute):not(.fixed):not(.sr-only)';
  const row = (value) => ({
    [`${off} &.flex:not(.flex-col):not(.flex-wrap) > *${flowing} + *${flowing}:not(.ml-auto)`]: { marginLeft: value },
    [`${off} &.inline-flex:not(.flex-col) > *${flowing} + *${flowing}:not(.ml-auto)`]: { marginLeft: value },
    [`${off} &.flex-wrap > *${flowing}:not(.ml-auto)`]: { marginRight: value },
    // An icon followed by bare text, which no selector can reach.
    [`${off} &:not(.flex-col) > svg:only-child`]: { marginRight: value },
  });
  const column = (value) => ({
    [`${off} &.flex-col > *${flowing} + *${flowing}:not(.mt-auto)`]: { marginTop: value },
    [`${off} &.flex-wrap > *${flowing}`]: { marginBottom: value },
  });
  matchUtilities({
    gap: (value) => ({ gap: value, ...row(value), ...column(value) }),
    'gap-x': (value) => ({ columnGap: value, ...row(value) }),
    'gap-y': (value) => ({ rowGap: value, ...column(value) }),
  }, { values: theme('gap') });
  matchUtilities({
    aspect: (value) => {
      const [width, height = 1] = String(value).split('/').map(Number);
      if (!width || !height) return {};
      return {
        '@supports not (aspect-ratio: 1)': {
          '&::before': { content: '""', float: 'left', paddingTop: `${(height / width) * 100}%` },
        },
      };
    },
  }, { values: theme('aspectRatio') });
});

/** @type {import('tailwindcss').Config} */
export default {
  // A tap leaves `hover:` styles stuck on the element until the next tap, so
  // they apply only where a pointer can hover.
  future: { hoverOnlyWhenSupported: true },
  corePlugins: { gap: false },
  content: [
    './index.html',
    './src/**/*.{js,ts,jsx,tsx}',
  ],
  theme: {
    extend: {
      height: { screen: 'calc(100 * var(--app-vh))' },
      minHeight: { screen: 'calc(100 * var(--app-vh))' },
      colors: {
        // ── AETHER DRIFT TOKENS ──
        // RGB-channel variables enable Tailwind opacity modifiers (e.g. bg-accent-rose/10)
        surface: {
          base:     'rgb(var(--bg-base) / <alpha-value>)',
          channel:  'rgb(var(--bg-channel) / <alpha-value>)',
          chat:     'rgb(var(--bg-chat) / <alpha-value>)',
          members:  'rgb(var(--bg-members) / <alpha-value>)',
          elevated: 'rgb(var(--bg-elevated) / <alpha-value>)',
          // A panel lifted off the page: lighter than it in both themes.
          card:     'rgb(var(--bg-card) / <alpha-value>)',
          input:    'rgb(var(--bg-input) / <alpha-value>)',
          overlay:  'var(--bg-overlay)',
        },
        // Overlays that lighten the dark theme and darken the light one: fills,
        // hairlines and rings drawn over a surface, never over media.
        tint: 'rgb(var(--tint) / calc(<alpha-value> * var(--tint-strength)))',
        // A sunken area inside a panel.
        well: 'rgb(var(--well) / calc(<alpha-value> * var(--well-strength)))',
        // Text on a solid pastel accent (mint, amber, rose, status colours).
        'on-accent': 'rgb(var(--on-accent) / <alpha-value>)',
        thumb: 'rgb(var(--thumb) / <alpha-value>)',
        border: {
          hard: 'rgb(var(--border-hard) / <alpha-value>)',
          soft: 'rgb(var(--border-soft) / <alpha-value>)',
        },
        accent: {
          mint:            'rgb(var(--accent-mint) / <alpha-value>)',
          peach:           'rgb(var(--accent-peach) / <alpha-value>)',
          lavender:        'rgb(var(--accent-lavender) / <alpha-value>)',
          sky:             'rgb(var(--accent-sky) / <alpha-value>)',
          amber:           'rgb(var(--accent-amber) / <alpha-value>)',
          rose:            'rgb(var(--accent-rose) / <alpha-value>)',
          coral:           'rgb(var(--accent-coral) / <alpha-value>)',
          primary:         'rgb(var(--accent-primary) / <alpha-value>)',
          'primary-hover': 'rgb(var(--accent-primary-hover) / <alpha-value>)',
          'primary-active':'rgb(var(--accent-primary-active) / <alpha-value>)',
        },
        txt: {
          primary:   'rgb(var(--text-primary) / <alpha-value>)',
          secondary: 'rgb(var(--text-secondary) / <alpha-value>)',
          tertiary:  'rgb(var(--text-tertiary) / <alpha-value>)',
          // Placeholders and secondary actions: tertiary, softened per theme.
          faint:     'rgb(var(--text-tertiary) / calc(<alpha-value> * var(--faint)))',
          message:   'rgb(var(--text-message) / <alpha-value>)',
          link:      'rgb(var(--text-link) / <alpha-value>)',
          positive:  'rgb(var(--text-positive) / <alpha-value>)',
          warning:   'rgb(var(--text-warning) / <alpha-value>)',
          danger:    'rgb(var(--text-danger) / <alpha-value>)',
        },
        interactive: {
          hover:    'var(--interactive-hover)',
          active:   'var(--interactive-active)',
          selected: 'var(--interactive-selected)',
          muted:    'rgb(var(--interactive-muted) / <alpha-value>)',
        },
        status: {
          online:  'rgb(var(--status-online) / <alpha-value>)',
          idle:    'rgb(var(--status-idle) / <alpha-value>)',
          dnd:     'rgb(var(--status-dnd) / <alpha-value>)',
          offline: 'rgb(var(--status-offline) / <alpha-value>)',
        },
        glass: {
          bg:        'var(--glass-bg)',
          border:    'var(--glass-border)',
          highlight: 'var(--glass-highlight)',
          ring:      'var(--glass-ring)',
        },
        notification: 'rgb(var(--notification) / <alpha-value>)',
      },
      opacity: { faint: 'var(--faint)' },
      boxShadow: {
        'header': '0 1px 0 rgb(4 4 5 / calc(0.2 * var(--shadow-strength))), 0 1.5px 0 rgb(6 6 7 / calc(0.05 * var(--shadow-strength))), 0 2px 0 rgb(4 4 5 / calc(0.05 * var(--shadow-strength)))',
        'elevation-low': '0 1px 0 rgb(4 4 5 / calc(0.2 * var(--shadow-strength))), 0 1.5px 0 rgb(6 6 7 / calc(0.05 * var(--shadow-strength))), 0 2px 0 rgb(4 4 5 / calc(0.05 * var(--shadow-strength)))',
        'elevation-high': '0 8px 16px rgb(0 0 0 / calc(0.24 * var(--shadow-strength)))',
        'glass': '0 2px 8px rgb(0 0 0 / calc(0.25 * var(--shadow-strength))), 0 8px 24px rgb(0 0 0 / calc(0.15 * var(--shadow-strength))), inset 0 1px 0 var(--glass-highlight)',
        'input': 'inset 0 1px 2px rgb(0 0 0 / calc(0.25 * var(--shadow-strength)))',
      },
      fontFamily: {
        sans: ['DM Sans', '-apple-system', 'BlinkMacSystemFont', 'system-ui', 'sans-serif'],
      },
      animation: {
        'slide-up-sheet': 'slide-up-sheet 200ms ease-out',
        'slide-in-right': 'slide-in-right 180ms ease-out',
      },
      keyframes: {
        'slide-up-sheet': {
          '0%': { transform: 'translateY(100%)' },
          '100%': { transform: 'translateY(0)' },
        },
        'slide-in-right': {
          '0%': { transform: 'translateX(100%)' },
          '100%': { transform: 'translateX(0)' },
        },
      },
    },
  },
  plugins: [
    ({ addVariant }) => {
      addVariant('desktop', 'html[data-viewport="desktop"] &');
      // A finger is the main pointer: phones and tablets, not touchscreen
      // laptops (platform/touchInput.ts). After `desktop`, so it wins over it.
      addVariant('touch', 'html[data-touch] &');
    },
    legacyEngine,
  ],
};
