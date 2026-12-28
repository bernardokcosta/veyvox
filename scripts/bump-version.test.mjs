import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { findVersionedManifests, withCargoVersion, withLockedVersion } from './bump-version.mjs';

test('the release bump covers the Android APK version source', () => {
  assert.ok(findVersionedManifests().includes('packages/mobile/package.json'));
  const root = JSON.parse(readFileSync(new URL('../package.json', import.meta.url), 'utf8'));
  const mobile = JSON.parse(readFileSync(new URL('../packages/mobile/package.json', import.meta.url), 'utf8'));
  assert.equal(mobile.version, root.version);
});

const project = name => readFileSync(new URL(`../${name}`, import.meta.url), 'utf8').replaceAll('\r\n', '\n');

test('the release bump reaches the Rust server and leaves its dependencies alone', () => {
  const manifest = withCargoVersion(project('Cargo.toml'), '9.8.7');
  assert.equal(manifest.match(/^version = "9\.8\.7"$/gm)?.length, 1);

  const before = project('Cargo.lock').split('\n');
  const after = withLockedVersion(before.join('\n'), '9.8.7').split('\n');
  const changed = after.flatMap((line, index) => (line === before[index] ? [] : [before[index - 1]]));
  assert.ok(changed.includes('name = "veyvox"'));
  assert.ok(changed.includes('name = "veyvox-play"'));
  assert.ok(changed.every(name => name.startsWith('name = "veyvox')), changed.join('\n'));
});
