// Vitest setup: pins the environment config.ts sees at module-load time.
//
// NODE_ENV=test is what makes config.ts skip the checkout's `.env`, so the
// suite reads the same environment on a developer machine as in CI (which has
// no `.env`). Vitest sets NODE_ENV itself unless the shell already exported
// one, which is exactly the case this guards against; the two-instance harness
// sets the same value on every child it spawns.
//
// JWT_SECRET is the one key config.ts requires with no default. Without it,
// every test that transitively imports a server module aborts during import.
// `??=` keeps a value the shell exported deliberately.
//
// DB_PATH and UPLOAD_DIR default to the checkout's `data/`, which on a developer
// machine is a real instance. A test that reaches the database without setting
// its own path must get an empty one, and never open or migrate that.

import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { afterAll, beforeEach } from 'vitest';
import { _resetActionLimits } from '../src/utils/rateLimits.js';

process.env.NODE_ENV = 'test';
process.env.JWT_SECRET ??= 'test-only-jwt-secret-not-for-production-use!!';

const dataDir = fs.mkdtempSync(path.join(os.tmpdir(), 'veyvox-test-'));
process.env.DB_PATH = path.join(dataDir, 'backspace.db');
process.env.UPLOAD_DIR = path.join(dataDir, 'uploads');
afterAll(() => {
  try {
    fs.rmSync(dataDir, { recursive: true, force: true });
  } catch {
    // Windows keeps a database that is still open; the system clears its temporary folder.
  }
});

// Each test gets independent account/action capacity without bypassing enforcement.
beforeEach(_resetActionLimits);
