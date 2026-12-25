// ESLint flat config for every workspace package. `pnpm lint` runs it over the
// whole repository; CI runs the same command in its own job.
//
// Two mechanisms keep the run green without hollowing the rule set out:
//   - A few rules are switched off below, each with the reason at the switch:
//     either it does not apply to the files in question (CommonJS in build
//     scripts) or it has more existing violations than one task could work
//     through, in which case the comment names the count.
//   - Violations that predate the lint step stay recorded in
//     eslint-suppressions.json. The rule keeps firing on new code; only the
//     counted, already-present occurrences are ignored. Regenerate with
//     `pnpm lint:suppress`, prune with `pnpm lint:prune`.
//
// tsc already reports undefined identifiers in TypeScript, so `no-undef` is on
// only for the plain JavaScript files no tsconfig covers.

const tseslint = require('typescript-eslint');
const reactHooks = require('eslint-plugin-react-hooks');

// ESLint's built-in environments do not exist in flat config, and the `globals`
// package is not worth a dependency for the handful of plain JS files here.
const nodeGlobals = {
  process: 'readonly',
  console: 'readonly',
  Buffer: 'readonly',
  URL: 'readonly',
  URLSearchParams: 'readonly',
  TextEncoder: 'readonly',
  TextDecoder: 'readonly',
  AbortController: 'readonly',
  fetch: 'readonly',
  crypto: 'readonly',
  WebSocket: 'readonly',
  setTimeout: 'readonly',
  clearTimeout: 'readonly',
  setInterval: 'readonly',
  clearInterval: 'readonly',
  setImmediate: 'readonly',
  queueMicrotask: 'readonly',
  structuredClone: 'readonly',
};

const commonjsGlobals = {
  ...nodeGlobals,
  require: 'readonly',
  module: 'writable',
  exports: 'writable',
  __dirname: 'readonly',
  __filename: 'readonly',
};

module.exports = tseslint.config(
  {
    ignores: [
      '**/node_modules/**',
      '**/dist/**',
      '**/dist-electron/**',
      // electron-builder's resource directory, which holds only the app icons
      // it packs. Named rather than globbed as `**/build/**`: that pattern
      // also matched packages/web/src/build, the dev Content-Security-Policy
      // builder vite.config.ts imports, and `eslint .` reports nothing about
      // a source file it was told to skip.
      'packages/desktop/build/**',
      '**/installers/**',
      '**/coverage/**',
      // Runtime data, not source: the SQLite database, uploads and backups.
      'data/**',
      // Vite PWA output.
      'packages/web/dev-dist/**',
      // Local scratch: agent worktrees are full second checkouts of this repo,
      // and the harness directories hold generated fixtures.
      '.claude/**',
      // Ignored local operational evidence, not source or CI test fixtures.
      '.superpowers/**',
      // Vendored third-party agent skills (superpowers, etc.): not project
      // source, maintained upstream of this repo. Same category as the
      // vendored uPlot bundle ignored below.
      '.agents/**',
      '.worktrees/**',
      '.metrics-data/**',
      '.metrics-init/**',
      'tests/.tmp/**',
    ],
  },

  tseslint.configs.recommended,

  {
    linterOptions: {
      // Off because the codebase carries eslint-disable comments for rules this
      // config does not enable (no-control-regex from eslint's own recommended
      // set, @typescript-eslint/consistent-type-assertions from the stylistic
      // set), which the check reports as unused. Turn back on once those rule
      // sets are enabled or the eight stale comments are deleted.
      reportUnusedDisableDirectives: 'off',
    },
  },

  {
    // Plain JavaScript that no tsconfig covers: build scripts, release tooling
    // and the two web config files. CommonJS by design, so the ES-module import
    // rule does not apply to them.
    files: ['**/*.js', '**/*.cjs'],
    languageOptions: {
      sourceType: 'commonjs',
      globals: commonjsGlobals,
    },
    rules: {
      'no-undef': 'error',
      '@typescript-eslint/no-require-imports': 'off',
    },
  },

  {
    // k6 load scripts (scripts/load): ES modules run by the external k6
    // binary, which has its own globals and none of Node's.
    files: ['scripts/load/*.k6.js'],
    languageOptions: {
      sourceType: 'module',
      globals: {
        __ENV: 'readonly', __VU: 'readonly', __ITER: 'readonly', open: 'readonly', console: 'readonly',
        setTimeout: 'readonly', clearTimeout: 'readonly', setInterval: 'readonly', clearInterval: 'readonly',
      },
    },
  },

  {
    // ES-module Node scripts: version bump, icon generation, the i18n check
    // and the Flatpak manifest tooling.
    files: ['**/*.mjs'],
    languageOptions: {
      sourceType: 'module',
      globals: nodeGlobals,
    },
    rules: {
      'no-undef': 'error',
    },
  },

  {
    // The game that scripts/load/game-call.mjs opens: a page without a build step.
    files: ['scripts/load/game-probe/web/*.js'],
    languageOptions: {
      sourceType: 'script',
      globals: {
        window: 'readonly', document: 'readonly', performance: 'readonly', parent: 'readonly',
        Worker: 'readonly', Blob: 'readonly', URL: 'readonly', requestAnimationFrame: 'readonly',
        innerWidth: 'readonly', innerHeight: 'readonly', location: 'readonly',
      },
    },
  },
  {
    // The theme script index.html loads first (theme-init.js), and the ones the
    // generated service worker imports (vite.config.ts,
    // `workbox.importScripts`). Classic scripts, no bundler.
    files: ['packages/web/public/**/*.js'],
    languageOptions: {
      sourceType: 'script',
      globals: { self: 'readonly', console: 'readonly', window: 'readonly', document: 'readonly', localStorage: 'readonly' },
    },
    rules: {
      'no-undef': 'error',
    },
  },

  {
    // React code. packages/desktop holds only main-process and preload code
    // today; the glob is here so renderer code added later is covered.
    files: ['packages/web/**/*.{ts,tsx}', 'packages/desktop/**/*.tsx'],
    ...reactHooks.configs.flat['recommended-latest'],
    rules: {
      ...reactHooks.configs.flat['recommended-latest'].rules,
      // Raised from the plugin's default of 'warn' so the 13 sites that
      // already miss a dependency can be recorded in the suppressions file and
      // a new one fails the run instead of printing a line nobody reads.
      'react-hooks/exhaustive-deps': 'error',

      // The four rules below are off because each has more existing
      // violations than this task could fix, not because the rule is wrong
      // for this codebase. The other thirteen rules in the plugin's
      // recommended set are on, most of them from the same React Compiler
      // group these four belong to, so this is not "the compiler rules are
      // off". Each is off on its own count, measured with
      // `eslint packages/web/src --rule '{"<rule>": "error"}'`:
      //   set-state-in-effect          89 sites
      //   refs                         42 sites
      //   preserve-manual-memoization   6 sites
      //   purity                        5 sites
      // Turning one back on means fixing its sites or recording them in
      // eslint-suppressions.json, the way immutability's one remaining site
      // is recorded below.
      'react-hooks/set-state-in-effect': 'off',
      'react-hooks/refs': 'off',
      'react-hooks/preserve-manual-memoization': 'off',
      'react-hooks/purity': 'off',

      // react-hooks/immutability stays on (it caught a direct write to a prop
      // in FederationPanel). Its one remaining site is
      // components/layout/DmSearchBar.tsx, recorded in
      // eslint-suppressions.json: the rule reports `close()` inside an effect
      // declared above `const close = useCallback(...)` as read before
      // declaration. Under the React Compiler that ordering matters; without
      // it the effect body runs after the whole component body, so `close` is
      // initialised by the time the listener can fire. Drop the entry once
      // the declaration moves above the effect.
    },
  },
);
