import { test } from 'node:test';
import assert from 'node:assert/strict';
import { expectedDesktopAssets } from './desktop-release-assets.mjs';
import { verifyPackagedIdentity, verifyUpdaterPublisher } from './verify-desktop-build.mjs';

test('requires the exact Veyvox inventory and public canonical publisher', () => {
  const names = expectedDesktopAssets('1.17.0');
  assert.equal(names.length, 16);
  assert.ok(names.includes('Veyvox-1.17.0-win-arm64.exe'));
  assert.ok(names.includes('Veyvox-1.17.0-linux-amd64.deb'));
  assert.ok(names.includes('latest.yml'));
  assert.doesNotThrow(() => verifyUpdaterPublisher('provider: github\nowner: bernardokcosta\nrepo: veyvox\n'));
  assert.throws(() => verifyUpdaterPublisher('provider: github\nowner: bernardokcosta\nrepo: another\n'));
  assert.throws(() => verifyUpdaterPublisher('provider: github\nowner: bernardokcosta\nrepo: veyvox\nprivate: true\n'));
});

test('accepts only the app name, version, update cache and channel the package is built with', () => {
  const config = 'provider: github\nowner: bernardokcosta\nrepo: veyvox\nupdaterCacheDirName: veyvox-updater\n';
  for (const version of ['1.19.0', '1.19.0-beta-1']) {
    assert.doesNotThrow(() => verifyPackagedIdentity(config, { name: 'veyvox', version }, version));
  }
  assert.throws(() => verifyPackagedIdentity(config.replace('veyvox-updater', 'other-updater'), { name: 'veyvox', version: '1.19.0' }, '1.19.0'));
  assert.throws(() => verifyPackagedIdentity(`${config}channel: beta-1\n`, { name: 'veyvox', version: '1.19.0-beta-1' }, '1.19.0-beta-1'));
  assert.throws(() => verifyPackagedIdentity(config, { name: '@veyvox/desktop', version: '1.19.0' }, '1.19.0'));
  assert.throws(() => verifyPackagedIdentity(config, { name: 'veyvox', version: '1.19.0-beta-1' }, '1.19.0'));
});

test('the eight web installer choices match the exact release inventory', async () => {
  const fs = await import('node:fs/promises');
  const source = await fs.readFile(new URL('../packages/web/src/platform/desktopDownload.ts', import.meta.url), 'utf8');
  const choices = [...source.matchAll(/fileSuffix: '([^']+)', ext: '([^']+)'/g)].map(([, suffix, ext]) => `Veyvox-1.17.0${suffix}.${ext}`).sort();
  assert.equal(choices.length, 8);
  assert.deepEqual(choices, expectedDesktopAssets('1.17.0').filter(name => /\.(exe|dmg|deb|AppImage)$/.test(name)).sort());
});
