/// <reference types="vitest" />
import { defineConfig } from 'vite';
import react from '@vitejs/plugin-react';
import { VitePWA } from 'vite-plugin-pwa';
import path from 'path';
import { devCspPreamble } from './src/build/devCsp';
import { preloadStartupChunks } from './src/build/startupChunks';
import { PRECACHE_GLOB_PATTERNS, PRECACHE_MAX_FILE_BYTES } from './src/build/precache';
import { BASE_MANIFEST, localizedManifests } from './src/build/localizedManifests';

export default defineConfig({
  plugins: [
    devCspPreamble(),
    preloadStartupChunks(),
    localizedManifests(),
    react(),
    VitePWA({
      // 'prompt' keeps a new build waiting until SwAutoUpdate applies it, so an
      // update never reloads the page out from under a live voice session.
      registerType: 'prompt',
      includeAssets: ['icons/favicon-32.png', 'icons/favicon-16.png', 'icons/apple-touch-icon.png'],
      manifest: BASE_MANIFEST,
      workbox: {
        navigateFallback: '/index.html',
        navigateFallbackDenylist: [/^\/api/, /^\/ws/, /^\/uploads/],
        // No skipWaiting: a new worker activates only on SwAutoUpdate's
        // SKIP_WAITING message. The one exception is replacing a worker from
        // before that flow, which public/sw-rollover.js handles.
        // clientsClaim only matters on the first install, where there is no
        // older worker to replace.
        importScripts: ['sw-rollover.js'],
        clientsClaim: true,
        cleanupOutdatedCaches: true,
        // The precached file types; the CI size check reads the same list.
        globPatterns: PRECACHE_GLOB_PATTERNS,
        // CI fails when a precached file nears this limit; see src/build/precache.ts.
        maximumFileSizeToCacheInBytes: PRECACHE_MAX_FILE_BYTES,
      },
    }),
  ],
  build: {
    // Chromium 74 is the System WebView Android 10 shipped with, the oldest the
    // Android app runs on. The APIs and CSS that lowering cannot supply are in
    // src/platform/legacyEngine.ts and tailwind.config.js. The rest is Vite's
    // own default.
    target: ['chrome74', 'edge111', 'firefox114', 'safari16.4'],
  },
  // Audio worklets are the only workers, and always modules. The default format
  // rewrites `import.meta` to `self.location`, which their scope does not have:
  // RNNoise would then load without ever registering.
  worker: { format: 'es' },
  test: {
    globals: true,
    environment: 'jsdom',
    setupFiles: ['./src/test/setup.ts'],
    css: false,
  },
  resolve: {
    extensions: ['.tsx', '.ts', '.jsx', '.js', '.mjs', '.mts', '.json'],
    alias: {
      '@': path.resolve(import.meta.dirname, './src'),
    },
  },
  server: {
    port: Number(process.env.VITE_DEV_PORT) || 5173,
    proxy: {
      '/api': {
        target: `http://localhost:${process.env.VITE_API_PORT || '3005'}`,
        changeOrigin: false,
      },
      '/ws': {
        target: `ws://localhost:${process.env.VITE_API_PORT || '3005'}`,
        ws: true,
      },
    },
  },
});
