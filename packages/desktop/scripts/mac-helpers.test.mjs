import { test } from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { createRequire } from 'node:module';
import { readBuildYaml } from '../../../scripts/desktop-release-assets.mjs';
import macSigning from './macSign.js';

const { verifyMacHelperLayout } = macSigning;
const desktop = path.resolve(import.meta.dirname, '..');
const require = createRequire(path.join(desktop, 'package.json'));
const builder = createRequire(require.resolve('electron-builder/package.json'));
const buildLib = createRequire(builder.resolve('app-builder-lib/package.json'));
// Use the package's normal entry order before its internal macOS seam; a direct
// first import of electronMac.js hits the builder's PlatformPackager cycle.
buildLib('./out/index.js');
const { AppInfo } = require(path.join(path.dirname(builder.resolve('app-builder-lib/package.json')), 'out/appInfo.js'));
const { createMacApp } = buildLib('./out/electron/electronMac.js');
const { MacPackager } = buildLib('./out/macPackager.js');
const plistCodec = buildLib('plist');
const config = readBuildYaml(fs.readFileSync(path.join(desktop, 'electron-builder.yml'), 'utf8'));
const info = new AppInfo({ config, metadata: { ...JSON.parse(fs.readFileSync(path.join(desktop, 'package.json'), 'utf8')), ...config.extraMetadata } }, undefined, config.mac);
const suffixes = [' Helper', ' Helper (Renderer)', ' Helper (GPU)', ' Helper (Plugin)'];

/** The real check runs plutil on a Mac; this reads the same key. */
function plutil(file, args) {
  assert.equal(file, 'plutil');
  assert.equal(args[0], '-extract');
  return plistCodec.parse(fs.readFileSync(args.at(-1), 'utf8'))[args[1]];
}

/** The bundle the pinned packager makes of an Electron.app. No Mac binary runs. */
async function packagedApp(t) {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), 'veyvox-mac-packager-'));
  t.after(() => fs.rmSync(root, { recursive: true, force: true }));
  const contents = path.join(root, 'Electron.app', 'Contents');
  const writePlist = (file, value) => fs.writeFileSync(file, plistCodec.build(value));
  fs.mkdirSync(path.join(contents, 'MacOS'), { recursive: true });
  fs.writeFileSync(path.join(contents, 'MacOS', 'Electron'), 'unexecuted fixture');
  writePlist(path.join(contents, 'Info.plist'), { CFBundleName: 'Electron', CFBundleExecutable: 'Electron' });
  for (const suffix of suffixes) {
    const helper = path.join(contents, 'Frameworks', `Electron${suffix}.app`, 'Contents');
    fs.mkdirSync(path.join(helper, 'MacOS'), { recursive: true });
    fs.writeFileSync(path.join(helper, 'MacOS', 'Electron' + suffix), 'unexecuted helper fixture');
    writePlist(path.join(helper, 'Info.plist'), { CFBundleExecutable: 'Electron' + suffix });
  }
  await createMacApp({ appInfo: info, config, platformSpecificBuildOptions: config.mac, fileAssociations: [],
    info: { framework: { distMacOsAppName: 'Electron.app' } },
    applyCommonInfo: (value, contentsPath) => MacPackager.prototype.applyCommonInfo.call({ appInfo: info, config,
      platformSpecificBuildOptions: config.mac, getIconPath: async () => null }, value, contentsPath),
  }, root, null, false);
  return path.join(root, 'Veyvox.app');
}

function helperPlist(app, suffix) {
  return path.join(app, 'Contents', 'Frameworks', `Veyvox${suffix}.app`, 'Contents', 'Info.plist');
}

test('the packager names the app, its program and its helpers alike', async (t) => {
  const app = await packagedApp(t);
  const main = plistCodec.parse(fs.readFileSync(path.join(app, 'Contents', 'Info.plist'), 'utf8'));
  assert.equal(main.CFBundleName, 'Veyvox');
  assert.equal(main.CFBundleDisplayName, 'Veyvox');
  assert.equal(main.CFBundleExecutable, 'Veyvox');
  assert.equal(verifyMacHelperLayout(app, plutil), suffixes.length);
});

test('a bundle Electron could not find its helpers in is refused', async (t) => {
  const missing = await packagedApp(t);
  fs.rmSync(path.join(missing, 'Contents', 'Frameworks', 'Veyvox Helper (Renderer).app'), { recursive: true });
  assert.throws(() => verifyMacHelperLayout(missing, plutil), /Missing macOS helper/);

  const renamed = await packagedApp(t);
  fs.writeFileSync(helperPlist(renamed, ' Helper'), plistCodec.build({ CFBundleExecutable: 'unexpected' }));
  assert.throws(() => verifyMacHelperLayout(renamed, plutil), /Inconsistent macOS helper/);

  const unsafe = await packagedApp(t);
  fs.writeFileSync(path.join(unsafe, 'Contents', 'Info.plist'), plistCodec.build({ CFBundleName: '../outside' }));
  assert.throws(() => verifyMacHelperLayout(unsafe, plutil), /Invalid macOS helper name/);
});

test('signing seals the bundle after every other change', () => {
  const hook = fs.readFileSync(path.join(import.meta.dirname, 'afterPack.js'), 'utf8');
  assert.ok(hook.lastIndexOf('await flipElectronFuses(') > 0);
  assert.ok(hook.lastIndexOf('await flipElectronFuses(') < hook.lastIndexOf('signMacAppIfUnsigned('));
});
