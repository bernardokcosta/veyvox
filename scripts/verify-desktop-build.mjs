import fs from 'node:fs/promises';
import path from 'node:path';
import { parseArgs } from 'node:util';
import { pathToFileURL } from 'node:url';
import { createRequire } from 'node:module';
import { readBuildYaml, validateDesktopBuildGroup } from './desktop-release-assets.mjs';
import { verifySdrCapturePackage } from '../packages/desktop/scripts/verify-sdr-capture-package.mjs';
import macSigning from '../packages/desktop/scripts/macSign.js';

const desktop = createRequire(new URL('../packages/desktop/package.json', import.meta.url));
const builder = createRequire(desktop.resolve('electron-builder/package.json'));
const buildLib = createRequire(builder.resolve('app-builder-lib/package.json'));
const asar = buildLib('@electron/asar');

export function verifyUpdaterPublisher(text) {
  const config = readBuildYaml(text);
  if (config?.provider !== 'github' || config.owner !== 'bernardokcosta' || config.repo !== 'veyvox'
    || config.token || config.url || config.private) throw new Error('Packaged updater must target the public repository without credentials/alternate feed');
}
export function verifyPackagedIdentity(text, metadata, version) {
  verifyUpdaterPublisher(text);
  const config = readBuildYaml(text);
  // The updater follows the stable releases; a channel here would point it at another file.
  if (config.channel || config.updaterCacheDirName !== 'veyvox-updater' || metadata?.name !== 'veyvox' || metadata.version !== version) {
    throw new Error('Packaged app name, version, update cache or channel is wrong');
  }
}
export async function verifyDesktopBuild(directory, version, group) {
  const inventory = await validateDesktopBuildGroup(directory, version, group);
  const resourcePaths = {
    'release-windows': ['win-unpacked/resources', 'win-arm64-unpacked/resources'],
    'release-mac': ['mac/Veyvox.app/Contents/Resources', 'mac-arm64/Veyvox.app/Contents/Resources'],
    'release-linux-x64': ['linux-unpacked/resources'],
    'release-linux-arm64': ['linux-arm64-unpacked/resources'],
  }[group];
  for (const [index, relative] of resourcePaths.entries()) {
    const resources = path.join(directory, relative);
    const metadata = JSON.parse(asar.extractFile(path.join(resources, 'app.asar'), 'package.json').toString());
    verifyPackagedIdentity(await fs.readFile(path.join(resources, 'app-update.yml'), 'utf8'), metadata, version);
    if (group === 'release-mac') macSigning.verifyMacHelperLayout(path.resolve(resources, '../..'));
    if (group === 'release-windows') verifySdrCapturePackage(resources, index === 0 ? 'x64' : 'arm64');
  }
  return inventory;
}
if (process.argv[1] && import.meta.url === pathToFileURL(path.resolve(process.argv[1])).href) {
  const { values } = parseArgs({ options: { directory: { type: 'string' }, group: { type: 'string' } }, strict: true, allowPositionals: false });
  if (!values.directory || !values.group) throw new Error('Usage: --directory <build output> --group release-windows|release-mac|release-linux-x64|release-linux-arm64');
  const { version } = JSON.parse(await fs.readFile(new URL('../packages/desktop/package.json', import.meta.url), 'utf8'));
  const inventory = await verifyDesktopBuild(values.directory, version, values.group);
  console.log(`Verified ${values.group}: ${inventory.assets.length} assets, updater config and target resources`);
}
