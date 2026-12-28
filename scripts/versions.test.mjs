import { test } from 'node:test';
import assert from 'node:assert/strict';
import { androidVersionCode, isReleaseVersion } from './versions.mjs';

test('releases are three numbers, or a beta of them', () => {
  for (const version of ['1.0.3', '1.19.0', '1.19.0-beta-1', '1.19.0-beta-12']) {
    assert.ok(isReleaseVersion(version), version);
  }
  for (const version of ['v1.0.3', '1.0', '1.0.3-rc.1', '1.19.0-beta', '1.19.0-beta-0', '1.19.0 ']) {
    assert.ok(!isReleaseVersion(version), version);
  }
});

test('the APK of a stable version keeps its number', () => {
  assert.equal(androidVersionCode('1.18.7'), 0x01011207);
});

test('Android takes a beta for newer than what was before, and for older than what follows', () => {
  const inOrder = ['1.18.7', '1.18.199', '1.19.0-beta-1', '1.19.0-beta-2', '1.19.0-beta-55', '1.19.0', '1.19.1'];
  const codes = inOrder.map(androidVersionCode);
  assert.deepEqual(codes, [...new Set(codes)].sort((a, b) => a - b));
});

test('an APK cannot have a version there is no number for', () => {
  for (const version of ['1.300.0', '1.19.1-beta-1', '1.19.0-beta-56', 'nightly']) {
    assert.throws(() => androidVersionCode(version), version);
  }
});
