// ESLint for the JavaScript of the repository: the tooling, and what the page and the pages
// inside the app are made of besides Rust. `pnpm lint` runs it, and so does CI.

const js = require('@eslint/js');

/** What both Node and browsers have. The `globals` package is not worth a dependency. */
const everywhere = [
  'console', 'URL', 'URLSearchParams', 'TextEncoder', 'TextDecoder', 'AbortController', 'AbortSignal', 'fetch',
  'crypto', 'WebSocket', 'WebAssembly', 'setTimeout', 'clearTimeout', 'setInterval', 'clearInterval',
  'queueMicrotask', 'structuredClone', 'performance',
];
const node = [...everywhere, 'process', 'Buffer', 'setImmediate'];
const browser = [
  ...everywhere, 'window', 'document', 'navigator', 'location', 'screen', 'localStorage', 'sessionStorage', 'self',
  'caches', 'clients', 'indexedDB', 'Request', 'Response', 'Blob', 'Document', 'ShadowRoot', 'Element', 'HTMLElement',
  'HTMLInputElement', 'HTMLTextAreaElement', 'HTMLSelectElement', 'HTMLMediaElement', 'Event', 'DOMException',
  'MessageChannel', 'ResizeObserver', 'addEventListener', 'removeEventListener', 'postMessage', 'parent',
  'innerWidth', 'innerHeight', 'devicePixelRatio', 'matchMedia', 'getComputedStyle', 'getSelection', 'requestAnimationFrame', 'cancelAnimationFrame', 'btoa', 'atob',
  'Audio', 'AudioContext', 'AudioWorkletProcessor', 'registerProcessor', 'sampleRate', 'currentTime',
  'RTCPeerConnection', 'WebTransport', 'reportError',
];
/** What the scripts beside a game have from each other: they are put into one. */
const besideGames = ['Bridge', 'Sounds', 'isShortText', 'show'];
const readonly = (names) => Object.fromEntries(names.map((name) => [name, 'readonly']));

module.exports = [
  {
    ignores: [
      '**/node_modules/**',
      '**/target/**',
      'examples/games/*/dist/**',
      // Runtime data, not source: the SQLite database, uploads and backups.
      'data/**',
      // Local scratch: agent worktrees are full second checkouts of this repository.
      '.claude/**',
      '.superpowers/**',
      '.worktrees/**',
      // Not ours, and maintained elsewhere.
      '.agents/**',
      'vendor/**',
      // Runs in the engine of games, which takes the value of the script.
      'crates/game-js/**',
    ],
  },
  js.configs.recommended,
  {
    files: ['**/*.js', '**/*.cjs'],
    languageOptions: { sourceType: 'commonjs', globals: { ...readonly(node), ...readonly(['require', 'module', '__dirname']) } },
  },
  {
    files: ['**/*.mjs'],
    languageOptions: { sourceType: 'module', globals: readonly(node) },
  },
  {
    // Scripts of pages, which a browser runs as they are.
    files: ['crates/web/page/**/*.js', 'crates/{android,embed,pages}/src/**/*.js'],
    languageOptions: { sourceType: 'script', globals: readonly(browser) },
  },
  {
    // What a game imports, and the pages of the games here.
    files: ['crates/server/src/http/game_pages/*.js', 'examples/games/*/*.js', 'examples/games/*/web/**/*.js'],
    languageOptions: { sourceType: 'module', globals: readonly(browser) },
  },
  {
    files: ['crates/pages/src/page/*.js', 'crates/web/page/games.js'],
    languageOptions: { globals: readonly(besideGames) },
    rules: {
      'no-redeclare': ['error', { builtinGlobals: false }],
      'no-unused-vars': ['error', { varsIgnorePattern: `^(${besideGames.join('|')})$` }],
    },
  },
];
