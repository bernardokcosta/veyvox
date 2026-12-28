import { defineConfig } from 'vitest/config';

/** The client against a real server and, for `client.e2e.mjs`, in a real browser. */
export default defineConfig({
  test: {
    environment: 'node',
    include: ['e2e/**/*.e2e.mjs'],
    fileParallelism: false,
    testTimeout: 60_000,
    hookTimeout: 60_000,
  },
});
