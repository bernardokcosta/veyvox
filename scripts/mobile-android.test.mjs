import { test } from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { readBuildYaml, expectedDesktopAssets } from './desktop-release-assets.mjs';

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const read = (file) => fs.readFileSync(path.join(ROOT, file), 'utf8');
const workflow = (name) => readBuildYaml(read(`.github/workflows/${name}.yml`));

test('release publishes the APK on the same draft before flipping it public', () => {
  const release = workflow('release');
  assert.equal(release.jobs['mobile-apk'].uses, './.github/workflows/mobile-android.yml');
  assert.deepEqual(Object.keys(release.jobs['mobile-apk'].secrets).sort(), [
    'ANDROID_RELEASE_KEYSTORE_BASE64', 'ANDROID_RELEASE_KEYSTORE_PASSWORD',
  ]);
  assert.ok(release.jobs.publish.needs.includes('mobile-apk'));
  const steps = release.jobs.publish.steps.map((step) => step.run ?? step.with?.name ?? '');
  const blob = steps.join('\n');
  assert.ok(blob.includes('android-apk'));
  const draftIndex = steps.findIndex((step) => step.includes('--prepare'));
  const publishIndex = steps.findIndex((step) => step.includes('--publish'));
  assert.ok(draftIndex >= 0 && publishIndex > draftIndex);
  assert.match(steps[publishIndex], /publish-desktop-release\.mjs .*--release-id .*--android-directory android-apk .*--publish/);
  assert.doesNotMatch(blob, /--clobber/);
  assert.doesNotMatch(blob, /gh api .*\/releases\//);
  // Desktop inventory is untouched: still exactly the 22 installer/manifest assets.
  assert.equal(expectedDesktopAssets('1.17.17').length, 22);
  assert.ok(!expectedDesktopAssets('1.17.17').some((name) => name.endsWith('.apk')));
});

test('the app is made with the tools that its workflow installs', () => {
  const builder = read('crates/package/src/android.rs');
  const jobs = workflow('mobile-android').jobs;
  const installed = Object.values(jobs)
    .flatMap(({ steps }) => steps.map((step) => step.with?.packages ?? ''))
    .join(' ');
  for (const [name, folder] of [['PLATFORM', 'platforms'], ['TOOLS', 'build-tools']]) {
    const [, version] = builder.match(new RegExp(`const ${name}: &str = "([^"]+)";`));
    assert.ok(installed.includes(`${folder};${version}`), `${folder};${version}`);
  }
  assert.match(installed, /\bndk;30\./);
});

// Android knows the app by both, and by the key.
test('the app keeps the name under which people have it', () => {
  const manifest = read('crates/android/AndroidManifest.xml');
  assert.match(manifest, /package="io\.github\.bernardokcosta\.veyvox"/);
  assert.match(manifest, /android:name="\.VeyvoxActivity"/);
});
