import { test } from 'node:test';
import assert from 'node:assert/strict';
import { jobsFor } from './ci-changes.mjs';

const needed = (...files) => Object.entries(jobsFor(files)).filter(([, isNeeded]) => isNeeded).map(([job]) => job);

test('a pull request runs the long jobs its files are for', () => {
  assert.deepEqual(needed('docs/systems/voice.md', 'README.md'), []);
  assert.deepEqual(needed('crates/media/src/room.rs'), ['media', 'image']);
  assert.deepEqual(needed('crates/server/src/main.rs'), ['image']);
  assert.deepEqual(needed('packages/web/src/App.tsx'), ['image']);
  assert.deepEqual(needed('packages/desktop/src/main.ts'), ['windows']);
  assert.deepEqual(needed('docs/a.md', 'vendor/blitz-dom/src/lib.rs'), ['android']);
  assert.deepEqual(needed('crates/android/src/app.rs', 'crates/ui/src/app.rs'), ['image', 'android']);
  assert.deepEqual(needed('pnpm-lock.yaml'), ['image', 'windows']);
});

test('a change to CI itself, and a push, run all of them', () => {
  const all = ['media', 'image', 'windows', 'android'];
  assert.deepEqual(needed('.github/workflows/ci.yml'), all);
  assert.deepEqual(Object.values(jobsFor(undefined)), [true, true, true, true]);
});
