import { test } from 'node:test';
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import os from 'node:os';
import path from 'node:path';
import fs from 'node:fs/promises';
import { readFileSync } from 'node:fs';
import { runInNewContext } from 'node:vm';
import { BASELINES, NEW_NAMES, OLD_NAMES, installedVersion, packageFor, requireDisposableRunner, seedProfile, updatedWindowsLocation } from './verify-installed-update.mjs';
import { expectedDesktopPackages, readBuildYaml } from './desktop-release-assets.mjs';

const COMPUTERS = ['win32', 'darwin', 'linux'].flatMap(platform => ['x64', 'arm64'].map(arch => [platform, arch]));
const read = file => readFileSync(new URL(`../${file}`, import.meta.url), 'utf8');

test('has the digest of an old installer for every computer it runs on', () => {
  assert.deepEqual(Object.keys(BASELINES), ['1.18.7', '1.19.0-beta-2']);
  const suffixes = COMPUTERS.map(computer => packageFor(...computer));
  for (const { files } of Object.values(BASELINES)) {
    assert.deepEqual(Object.keys(files).sort(), [...suffixes].sort());
    for (const digest of Object.values(files)) assert.match(digest, /^[a-f0-9]{64}$/);
  }
  const packages = expectedDesktopPackages('1.2.3');
  for (const suffix of suffixes) assert.ok(packages.includes(`Veyvox-1.2.3-${suffix}`), suffix);
  assert.throws(() => packageFor('linux', 'riscv64'));
});

test('installed upgrade acceptance refuses to modify a non-runner OS account', () => {
  const result = spawnSync(process.execPath, [path.join(import.meta.dirname, 'verify-installed-update.mjs')], {
    env: { ...process.env, GITHUB_ACTIONS: '', RUNNER_TEMP: '', GITHUB_RUN_ID: '' }, encoding: 'utf8',
  });
  assert.notEqual(result.status, 0);
  assert.match(result.stderr, /only on disposable GitHub-hosted runners/);
});

test('expects the names of the app of Electron, which the new one keeps', () => {
  const config = readBuildYaml(read('packages/desktop/electron-builder.yml'));
  assert.deepEqual(NEW_NAMES, {
    id: config.appId, app: config.productName, linuxExecutable: config.linux.executableName,
    debianPackage: config.deb.packageName, autostartFile: 'veyvox.desktop',
  });
  const identity = read('crates/platform/src/identity.rs');
  for (const name of [NEW_NAMES.id, NEW_NAMES.app]) assert.ok(identity.includes(`"${name}"`), name);
  assert.equal(Object.values(NEW_NAMES).some(name => Object.values(OLD_NAMES).includes(name)), false);
});

test('expects a pre-release under the version each package manager gives it', () => {
  assert.equal(installedVersion('1.19.0-beta-1', 'linux'), '1.19.0~beta~1');
  assert.equal(installedVersion('1.19.0-beta-1', 'win32'), '1.19.0-beta-1');
  assert.equal(installedVersion('1.19.0', 'linux'), '1.19.0');
});

test('expects only a default Windows folder to be renamed', () => {
  assert.equal(updatedWindowsLocation('C:\\Users\\alice\\AppData\\Local\\Programs\\Backspace Fork'), 'C:\\Users\\alice\\AppData\\Local\\Programs\\Veyvox');
  assert.equal(updatedWindowsLocation('D:\\Apps\\Chat'), 'D:\\Apps\\Chat');
});

const hosted = { GITHUB_ACTIONS: 'true', RUNNER_ENVIRONMENT: 'github-hosted', VEYVOX_INSTALL_ACCEPTANCE: '1', GITHUB_RUN_ID: '123', RUNNER_TEMP: '/runner/temp', GITHUB_WORKSPACE: '/runner/workspace', RUNNER_OS: 'Linux' };
test('requires every independent runner/opt-in guard and a matching OS', () => {
  assert.doesNotThrow(() => requireDisposableRunner(hosted, 'linux'));
  for (const key of Object.keys(hosted)) assert.throws(() => requireDisposableRunner({ ...hosted, [key]: '' }, 'linux'));
  assert.throws(() => requireDisposableRunner({ ...hosted, RUNNER_ENVIRONMENT: 'self-hosted' }, 'linux'));
  assert.throws(() => requireDisposableRunner(hosted, 'win32'));
});

test('the invented profile is a complete one of the old app', async t => {
  const folder = await fs.mkdtemp(path.join(os.tmpdir(), 'veyvox-profile-'));
  t.after(() => fs.rm(folder, { recursive: true, force: true }));
  await seedProfile(folder);
  assert.deepEqual(JSON.parse(await fs.readFile(path.join(folder, 'instance-url.json'))), { url: 'https://chat.example.com/' });
  const pages = path.join(folder, 'Local Storage', 'leveldb');
  const manifest = (await fs.readFile(path.join(pages, 'CURRENT'), 'utf8')).trim();
  assert.ok((await fs.readdir(pages)).includes(manifest));
});

test('installer paths stay argument data and never share the shell interpreter helper', () => {
  const source = read('scripts/verify-installed-update.mjs');
  assert.doesNotMatch(source, /\brun\(\s*['"](?:sh|bash|cmd(?:\.exe)?|powershell(?:\.exe)?)['"]/i);
  const declaration = source.match(/^const run = .+;$/m)?.[0];
  assert.ok(declaration);
  const parameters = { file: 'hdiutil', args: ['attach', '/fixture/space \';$(not-a-command)/app.dmg'], options: { cwd: '/fixture/working directory' } };
  let call;
  runInNewContext(`${declaration}\nrun(parameters.file, parameters.args, parameters.options);`, {
    parameters, execFileSync: (...args) => { call = args; return '  success\n'; },
  });
  assert.equal(call[0], parameters.file);
  assert.deepEqual(call[1], parameters.args);
  assert.equal(call[2].cwd, parameters.options.cwd);
  assert.equal(call[2].shell, false);
});
