import assert from 'node:assert/strict';
import fs from 'node:fs/promises';
import path from 'node:path';
import { spawnSync } from 'node:child_process';
import { test } from 'node:test';
import { assembleDesktopPackages, expectedDesktopAssets, expectedDesktopPackages, isPrerelease, readBuildYaml, validateDesktopRelease } from './desktop-release-assets.mjs';
import { BASELINES } from './verify-installed-update.mjs';
import { releaseFixture } from './fixtures/desktop-release.mjs';

const GROUPS = ['release-windows-x64', 'release-windows-arm64', 'release-mac-x64', 'release-mac-arm64', 'release-linux-x64', 'release-linux-arm64'];
const root = new URL('../', import.meta.url);
const workflow = readBuildYaml(await fs.readFile(new URL('.github/workflows/release.yml', root), 'utf8'));

const VERSION = '1.15.1';

test('exact inventory covers twenty-two unique files and every updater reference', async (t) => {
  const directory = await releaseFixture(t);
  assert.equal(new Set(expectedDesktopAssets(VERSION)).size, 22);
  const inventory = await validateDesktopRelease(directory, VERSION);
  assert.equal(inventory.assets.length, 22);
  assert.ok(inventory.assets.every((asset) => asset.size > 0 && /^[a-f0-9]{64}$/.test(asset.sha256) && /^[A-Za-z0-9+/]{86}==$/.test(asset.sha512)));
  for (const version of ['v1.15.1', '1.15.1-beta', '1.15.1-beta-0', '1.15.1-beta-1-', '1.15.1-beta/1', '../1.15.1', '']) assert.throws(() => expectedDesktopAssets(version));
});

test('a pre-release has the same inventory and keeps the manifest names of a stable release', async (t) => {
  const version = '1.19.0-beta-1';
  const directory = await releaseFixture(t, version);
  const { assets } = await validateDesktopRelease(directory, version);
  assert.equal(assets.length, 22);
  assert.deepEqual(assets.map(({ name }) => name).filter((name) => name.endsWith('.yml')),
    ['latest-linux-arm64.yml', 'latest-linux.yml', 'latest-mac.yml', 'latest.yml']);
  assert.equal(isPrerelease(version), true);
  assert.equal(isPrerelease('1.19.0'), false);
  await assert.rejects(validateDesktopRelease(directory, '1.19.0'), /unexpected|missing/i);
});

test('before the job with the key, the release has everything but the signed list', async (t) => {
  const directory = await releaseFixture(t);
  await assert.rejects(validateDesktopRelease(directory, VERSION, { isSigned: false }), /Unexpected release asset: veyvox-update.json/);
  for (const name of ['veyvox-update.json', 'veyvox-update.json.sig']) await fs.unlink(path.join(directory, name));
  assert.equal((await validateDesktopRelease(directory, VERSION, { isSigned: false })).assets.length, 20);
  await assert.rejects(validateDesktopRelease(directory, VERSION), /Missing release asset: veyvox-update.json/);
});

test('a signed list about other packages is refused', async (t) => {
  const directory = await releaseFixture(t); const file = path.join(directory, 'veyvox-update.json');
  const original = JSON.parse(await fs.readFile(file, 'utf8'));
  for (const mutation of [
    (list) => { list.version = '1.15.0'; },
    (list) => { list.packages.pop(); },
    (list) => { list.packages[1] = list.packages[0]; },
    (list) => { list.packages[0].size += 1; },
    (list) => { list.packages[0].sha256 = list.packages[1].sha256; },
  ]) {
    const list = structuredClone(original); mutation(list);
    await fs.writeFile(file, JSON.stringify(list)); await assert.rejects(validateDesktopRelease(directory, VERSION), /signed list/);
  }
  await fs.writeFile(file, JSON.stringify(original));
  await fs.writeFile(`${file}.sig`, 'not a signature'); await assert.rejects(validateDesktopRelease(directory, VERSION), /signature/);
});

test('the names are those that the packaging program makes', async () => {
  const source = await fs.readFile(new URL('crates/package/src/release.rs', root), 'utf8');
  const engines = [...source.matchAll(/"(Veyvox-1\.2\.3-[^"]+)"/g)].map(([, name]) => name);
  const packages = await fs.readFile(new URL('crates/package/tests/names.txt', root), 'utf8');
  assert.deepEqual([...packages.trim().split(/\r?\n/), ...engines].sort(), expectedDesktopPackages('1.2.3'));
});

test('the ten choices in the settings are the packages of a release', async () => {
  const source = await fs.readFile(new URL('crates/ui/src/windows/settings/downloads.rs', root), 'utf8');
  const names = source.slice(source.indexOf('const fn file'), source.indexOf('fn address'));
  const choices = [...names.matchAll(/=> "([^"]+)"/g)].map(([, suffix]) => `Veyvox-1.17.0-${suffix}`).sort();
  assert.equal(choices.length, 10);
  assert.deepEqual(choices, expectedDesktopPackages('1.17.0').filter((name) => !name.includes('.engine.')));
});

test('no job before the signature can write a release or see a key', () => {
  const { build, validate, installed, 'installed-rpm': fedora, sign, publish } = workflow.jobs;
  assert.equal(workflow.concurrency['cancel-in-progress'], false);
  for (const job of [build, validate, installed, fedora]) assert.doesNotMatch(JSON.stringify(job), /secrets\./);
  for (const job of [build, installed, fedora, sign]) assert.deepEqual(job.permissions, { contents: 'read' });
  assert.doesNotMatch(JSON.stringify(build), /GH_TOKEN/);
  assert.deepEqual(Object.values(workflow.jobs).filter((job) => job.permissions?.contents === 'write'), [publish]);

  const withKey = sign.steps.filter((step) => JSON.stringify(step).includes('secrets.'));
  assert.deepEqual(withKey.map(({ run }) => run), ['target/debug/veyvox-package sign --out release-assets']);
});

test('only a tag is signed and published, after every build and every proof', () => {
  const { validate, installed, 'installed-rpm': fedora, sign, publish } = workflow.jobs;
  assert.ok(workflow.on.pull_request && Object.hasOwn(workflow.on, 'workflow_dispatch'));
  for (const job of [sign, publish]) assert.match(job.if, /github.event_name == 'push'.*refs\/tags\//);
  assert.equal(validate.needs, 'build');
  for (const job of [installed, fedora]) assert.deepEqual(job.needs, ['build', 'validate']);
  assert.deepEqual(sign.needs, ['validate', 'installed', 'installed-rpm']);
  assert.deepEqual(publish.needs, ['build', 'mobile-apk', 'validate', 'installed', 'installed-rpm', 'sign']);
  assert.ok(publish.steps.some((step) => step.run?.includes('ci.yml/runs?head_sha=$COMMIT')));
});

test('every package is built and installed on a computer of its kind', () => {
  const { build, installed, 'installed-rpm': fedora } = workflow.jobs;
  assert.deepEqual(build.strategy.matrix.include.map(({ artifact }) => artifact), GROUPS);
  assert.deepEqual(installed.strategy.matrix.computer.map(({ artifact }) => artifact).sort(), [...GROUPS].sort());
  assert.deepEqual(installed.strategy.matrix.baseline, Object.keys(BASELINES));
  assert.deepEqual(fedora.strategy.matrix.include.map(({ artifact }) => artifact), GROUPS.slice(4));
  // The app without the public key would never update itself, and a release must not be one.
  const steps = build.steps.map((step) => step.run ?? '');
  const key = steps.findIndex((run) => run.includes('VEYVOX_UPDATE_KEY')); const app = steps.findIndex((run) => run.includes('package-app.sh'));
  assert.ok(key >= 0 && app > key);
  assert.equal(build.steps[app].env.VEYVOX_UPDATE_KEY, '${{ vars.VEYVOX_UPDATE_KEY }}');
});

test('the scripts in the workflow, and the one that it starts, can be read by bash', async () => {
  const scripts = Object.values(workflow.jobs).flatMap((job) => job.steps ?? []).map((step) => step.run).filter(Boolean);
  scripts.push(await fs.readFile(new URL('scripts/package-app.sh', root), 'utf8'));
  for (const input of scripts) {
    const parsed = spawnSync('bash', ['-n'], { input: input.replaceAll('\r\n', '\n').replace(/\$\{\{.*?\}\}/g, 'x'), encoding: 'utf8' });
    assert.equal(parsed.status, 0, `${parsed.stderr}\n${input}`);
  }
});

test('the actual workflow bootstrap snippet writes the selected release id to GitHub output', async (t) => {
  const directory = await releaseFixture(t);
  const step = workflow.jobs.publish.steps.find((step) => step.id === 'bootstrap');
  const line = step.run.split('\n').find((line) => line.startsWith('node --input-type=module -e '));
  const code = /-e '(.+)'$/.exec(line)?.[1]; assert.ok(code);
  await fs.writeFile(path.join(directory, 'release-id.json'), JSON.stringify({ releaseId: 42 }));
  const output = path.join(directory, 'github-output');
  const result = spawnSync(process.execPath, ['--input-type=module', '-e', code], { cwd: directory, env: { ...process.env, GITHUB_OUTPUT: output }, encoding: 'utf8' });
  assert.equal(result.status, 0, result.stderr);
  assert.equal(await fs.readFile(output, 'utf8'), 'release-id=42\n');
});

test('missing, empty and truncated assets fail before publication', async (t) => {
  const directory = await releaseFixture(t);
  const asset = path.join(directory, `Veyvox-${VERSION}-win-arm64.exe`);
  const bytes = await fs.readFile(asset);
  await fs.writeFile(asset, bytes.subarray(0, 3));
  await assert.rejects(validateDesktopRelease(directory, VERSION), /hash|size/i);
  await fs.writeFile(asset, ''); await assert.rejects(validateDesktopRelease(directory, VERSION), /empty/i);
  await fs.unlink(asset); await assert.rejects(validateDesktopRelease(directory, VERSION), /missing/i);
});

test('rejects wrong versions, unsafe references and a missing ARM updater entry', async (t) => {
  const directory = await releaseFixture(t); const file = path.join(directory, 'latest.yml');
  const original = JSON.parse(await fs.readFile(file, 'utf8'));
  for (const bad of ['../x.exe', '/absolute.exe', 'C:\\x.exe', '%2e%2e%2fx.exe', 'https://other.test/x.exe', 'file.exe?token=x']) {
    const manifest = structuredClone(original); manifest.files[1].url = bad;
    await fs.writeFile(file, JSON.stringify(manifest)); await assert.rejects(validateDesktopRelease(directory, VERSION));
  }
  for (const mutation of [
    (value) => { value.version = '1.15.0'; },
    (value) => { value.files.pop(); },
    (value) => { value.files[1].size = -1; },
    (value) => { value.files[1].sha512 = value.files[0].sha512; },
    (value) => { value.sha512 = value.files[1].sha512; },
    (value) => { value.path = value.files[1].url; value.sha512 = value.files[1].sha512; },
    (value) => { value.packages = { arm64: { path: 'https://foreign.test/package' } }; },
    (value) => { value.files.push(value.files[0]); },
  ]) {
    const manifest = structuredClone(original); mutation(manifest);
    await fs.writeFile(file, JSON.stringify(manifest)); await assert.rejects(validateDesktopRelease(directory, VERSION));
  }
});

test('rejects unexpected files, nested/duplicate basenames and symlink escapes', async (t) => {
  const directory = await releaseFixture(t);
  await fs.mkdir(path.join(directory, 'hidden'));
  await fs.copyFile(path.join(directory, 'latest.yml'), path.join(directory, 'hidden', 'latest.yml'));
  await assert.rejects(validateDesktopRelease(directory, VERSION), /regular file/i);
  await fs.rm(path.join(directory, 'hidden'), { recursive: true });
  await fs.writeFile(path.join(directory, 'unexpected.zip'), 'x');
  await assert.rejects(validateDesktopRelease(directory, VERSION), /unexpected/i);
  await fs.unlink(path.join(directory, 'unexpected.zip'));
  const outside = await fs.mkdtemp(path.join(path.dirname(directory), 'release-outside-'));
  t.after(() => fs.rm(outside, { recursive: true, force: true }));
  await fs.symlink(outside, path.join(directory, 'release-windows-x64'), 'junction');
  await assert.rejects(validateDesktopRelease(directory, VERSION), /symlink|regular/i);
});

test('assembles the packages of all six builds, once and complete', async (t) => {
  const directory = await releaseFixture(t);
  const grouped = `${directory}-grouped`; const assembled = `${directory}-assembled`;
  t.after(() => Promise.all([fs.rm(grouped, { recursive: true, force: true }), fs.rm(assembled, { recursive: true, force: true })]));
  for (const group of GROUPS) {
    await fs.mkdir(path.join(grouped, group), { recursive: true });
    for (const name of expectedDesktopPackages(VERSION, group)) await fs.copyFile(path.join(directory, name), path.join(grouped, group, name));
  }
  await assembleDesktopPackages(grouped, assembled, VERSION);
  assert.deepEqual((await fs.readdir(assembled)).sort(), expectedDesktopPackages(VERSION));
  await assert.rejects(assembleDesktopPackages(grouped, assembled, VERSION), /exist/i);

  await fs.rm(assembled, { recursive: true });
  const misplaced = path.join(grouped, 'release-mac-x64', 'latest.yml');
  await fs.copyFile(path.join(directory, 'latest.yml'), misplaced);
  await assert.rejects(assembleDesktopPackages(grouped, assembled, VERSION), /Unexpected release asset: latest.yml/);
  await fs.unlink(misplaced);
  await fs.rm(path.join(grouped, 'release-linux-arm64'), { recursive: true });
  await assert.rejects(assembleDesktopPackages(grouped, assembled, VERSION), /all 6 builds/);
  await assert.rejects(fs.access(assembled));
});
