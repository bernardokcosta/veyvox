import { test } from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import { readBuildYaml } from './desktop-release-assets.mjs';

const directory = new URL('../.github/workflows/', import.meta.url);
const files = fs.readdirSync(directory);
const read = (file) => fs.readFileSync(new URL(file, directory), 'utf8');
const workflow = (file) => readBuildYaml(read(file));

test('the check that protects master waits for every job of CI', () => {
  const { required, ...jobs } = workflow('ci.yml').jobs;
  assert.equal(required.name, 'Build & test');
  assert.equal(required.if, 'always()');
  assert.deepEqual([...required.needs].sort(), Object.keys(jobs).sort());
});

test('the checks of security keep the names that protect master', () => {
  assert.deepEqual(Object.values(workflow('security.yml').jobs).map(({ name }) => name), [
    'Secret scan (gitleaks)', 'Dependency scan (OSV-Scanner)',
    'IaC/config scan (Trivy)', 'License compliance scan (Trivy)',
  ]);
  assert.equal(workflow('codeql.yml').jobs.analyze.name, 'Analyze (${{ matrix.language }})');
});

test('no failure is waved through where a pull request is checked', () => {
  for (const file of ['ci.yml', 'security.yml', 'codeql.yml', 'mobile-android.yml', 'native-sdr-capture.yml']) {
    assert.doesNotMatch(read(file), /continue-on-error/, file);
  }
});

test('actions of others are pinned to a commit, and tokens can only read by default', () => {
  for (const file of files) {
    for (const [, action] of read(file).matchAll(/uses: ([^\s#]+)/g)) {
      assert.match(action, /^\.\/|@[0-9a-f]{40}$/, `${file}: ${action}`);
    }
    assert.deepEqual(workflow(file).permissions, { contents: 'read' }, file);
  }
});

test('only a tag is built with the keys of the Android release', () => {
  const sign = workflow('mobile-android.yml').jobs['build-apk'].steps.find(({ env }) => env?.ANDROID_RELEASE_KEYSTORE_BASE64);
  for (const value of Object.values(sign.env)) {
    assert.match(value, /^\$\{\{ github\.ref_type == 'tag' && secrets\./);
  }
});
