import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { findVersionedManifests } from './bump-version.mjs';

test('the release bump covers the Android APK version source', () => {
  assert.ok(findVersionedManifests().includes('packages/mobile/package.json'));
  const root = JSON.parse(readFileSync(new URL('../package.json', import.meta.url), 'utf8'));
  const mobile = JSON.parse(readFileSync(new URL('../packages/mobile/package.json', import.meta.url), 'utf8'));
  assert.equal(mobile.version, root.version);
});
