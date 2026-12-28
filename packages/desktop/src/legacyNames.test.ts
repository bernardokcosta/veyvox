import fs from 'fs';
import path from 'path';
import { createRequire } from 'node:module';
import { describe, expect, it } from 'vitest';
import { APP_ID, APP_NAME } from './identity';
import { DEBIAN_EXECUTABLE } from './autoLaunch';
import { OLD_AUTOSTART_FILE, OLD_DEBIAN_EXECUTABLES, OLD_EXECUTABLE, OLD_LINK_SCHEME, oldMacBundles } from './legacyNames';

const desktop = path.resolve(__dirname, '..');
const desktopRequire = createRequire(path.join(desktop, 'package.json'));
const builderRequire = createRequire(desktopRequire.resolve('electron-builder/package.json'));
const packagerRequire = createRequire(builderRequire.resolve('app-builder-lib/package.json'));
const { UUID } = packagerRequire('builder-util-runtime') as {
  UUID: { v5(name: string, namespace: Buffer): string; parse(value: string): Buffer };
};
const yaml = packagerRequire('js-yaml') as { load(text: string): unknown };

interface BuilderConfig {
  appId: string;
  productName: string;
  extraMetadata: { name: string };
  protocols: { schemes: string[] }[];
  linux: { executableName: string; syncDesktopName: boolean };
  deb: { packageName: string; fpm: string[] };
  nsis: { guid: string };
}

function read(file: string): string {
  return fs.readFileSync(path.join(desktop, file), 'utf8');
}

const config = yaml.load(read('electron-builder.yml')) as BuilderConfig;

describe('the names the packages are built with', () => {
  it('are the ones the program uses', () => {
    const { desktopName } = JSON.parse(read('package.json')) as { desktopName: string };
    expect(config.appId).toBe(APP_ID);
    expect(config.productName).toBe(APP_NAME);
    expect(config.extraMetadata.name).toBe('veyvox');
    expect(desktopName).toBe(`${APP_ID}.desktop`);
    expect(config.linux.syncDesktopName).toBe(true);
    expect(DEBIAN_EXECUTABLE).toBe(`/opt/${APP_NAME}/${config.linux.executableName}`);
  });

  it('let the Debian package take the place of the one with the old name', () => {
    const oldPackage = OLD_AUTOSTART_FILE.replace(/\.desktop$/, '');
    expect(config.deb.packageName).toBe('veyvox');
    expect(config.deb.fpm).toEqual([`--conflicts=${oldPackage}`, `--replaces=${oldPackage}`, `--provides=${oldPackage}`]);
  });
});

describe('the installation Windows already knows', () => {
  it('is updated in place, because its id still comes from the old application id', () => {
    // Fixed in electron-builder: see ELECTRON_BUILDER_NS_UUID in its NsisTarget.
    const namespace = UUID.parse('50e065bc-3134-11e6-9bab-38c9862bdaf3');
    const nsisTarget = fs.readFileSync(packagerRequire.resolve('app-builder-lib/out/targets/nsis/NsisTarget.js'), 'utf8');
    expect(nsisTarget).toContain('50e065bc-3134-11e6-9bab-38c9862bdaf3');
    expect(config.nsis.guid).toBe(UUID.v5('io.github.bernardokcosta.backspacefork', namespace));
  });
});

describe('old names repeated where legacyNames.ts cannot be imported', () => {
  it('are the same in the Windows installer', () => {
    const installer = read('build/installer.nsh');
    expect(installer).toContain(`!define OLD_APP_NAME "${OLD_EXECUTABLE}"`);
    expect(installer).toContain(`!define OLD_APP_EXE "${OLD_EXECUTABLE}.exe"`);
    expect(installer).toContain(`"Software\\Classes\\${OLD_LINK_SCHEME}\\shell\\open\\command"`);
  });

  it('are the same in the link handlers and the bridge of the preload', () => {
    expect(config.protocols.flatMap(({ schemes }) => schemes)).toEqual(['veyvox', OLD_LINK_SCHEME]);
    expect(read('src/preload.ts')).toContain(`OLD_BRIDGE_NAME = '${OLD_LINK_SCHEME}'`);
  });

  it('are the same in the packaging hook', () => {
    expect(read('scripts/afterPack.js')).toContain(`OLD_LINUX_EXECUTABLE = '${OLD_EXECUTABLE}'`);
    expect(OLD_DEBIAN_EXECUTABLES).toContain(`/opt/${APP_NAME}/${OLD_EXECUTABLE}`);
  });
});

it('looks for the old macOS app where applications are installed', () => {
  expect(oldMacBundles('/Users/alice')).toEqual([
    '/Applications/Backspace Fork.app',
    '/Users/alice/Applications/Backspace Fork.app',
  ]);
});
