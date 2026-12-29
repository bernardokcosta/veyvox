import fs from 'node:fs/promises';
import { createReadStream, constants } from 'node:fs';
import path from 'node:path';
import { createHash } from 'node:crypto';
import { createRequire } from 'node:module';
import { pathToFileURL } from 'node:url';
import { parseArgs } from 'node:util';

// Build-time only: js-yaml 4, as electron-builder brings it. When packages/desktop is
// removed, js-yaml has to become a development dependency of its own.
const desktop = createRequire(new URL('../packages/desktop/package.json', import.meta.url));
const builder = createRequire(desktop.resolve('electron-builder/package.json'));
const buildLib = createRequire(builder.resolve('app-builder-lib/package.json'));
const yaml = buildLib('js-yaml');
// `1.19.0`, or a pre-release such as `1.19.0-beta-1`.
const RELEASE_VERSION = /^(0|[1-9]\d{0,8})\.(0|[1-9]\d{0,8})\.(0|[1-9]\d{0,8})(-(alpha|beta|rc)-[1-9]\d{0,3})?$/;
/** What each build job of release.yml makes, by the name of its artifact. */
const GROUPS = {
  'release-windows-x64': ['win-x64.exe', 'win-x64.engine.tar.xz'],
  'release-windows-arm64': ['win-arm64.exe', 'win-arm64.engine.tar.xz'],
  'release-mac-x64': ['mac-x64.dmg', 'mac-x64.engine.tar.xz'],
  'release-mac-arm64': ['mac-arm64.dmg', 'mac-arm64.engine.tar.xz'],
  'release-linux-x64': ['linux-x86_64.AppImage', 'linux-amd64.deb', 'linux-x86_64.rpm', 'linux-x64.engine.tar.xz'],
  'release-linux-arm64': ['linux-arm64.AppImage', 'linux-arm64.deb', 'linux-aarch64.rpm', 'linux-arm64.engine.tar.xz'],
};
/** The lists that installed apps of Electron read. The first package is for updaters that know only one. */
const FEEDS = {
  'latest.yml': ['win-x64.exe', 'win-arm64.exe'],
  'latest-mac.yml': ['mac-x64.dmg', 'mac-arm64.dmg'],
  'latest-linux.yml': ['linux-x86_64.AppImage', 'linux-amd64.deb'],
  'latest-linux-arm64.yml': ['linux-arm64.AppImage', 'linux-arm64.deb'],
};
/** The list that this app reads, and its signature (crates/update). */
const SIGNED_LIST = 'veyvox-update.json';
const SIGNATURE = `${SIGNED_LIST}.sig`;
const MAX_LIST = 65536;

export function readBuildYaml(text) { return yaml.load(text, { schema: yaml.JSON_SCHEMA }); }

export function isReleaseVersion(version) { return typeof version === 'string' && RELEASE_VERSION.test(version); }

/** Published for people who ask for it: never the latest release and never an automatic update. */
export function isPrerelease(version) { return version.includes('-'); }

const packageName = (version, suffix) => `Veyvox-${version}-${suffix}`;

function checkVersion(version) {
  if (!isReleaseVersion(version)) { throw new Error('Release version must look like 1.2.3 or 1.2.3-beta-4'); }
}

/** The packages that people install and those with Chromium, which the app loads by itself, from one build job or from all. */
export function expectedDesktopPackages(version, group) {
  checkVersion(version);
  if (group !== undefined && !Object.hasOwn(GROUPS, group)) { throw new Error('Unknown desktop artifact group'); }

  const suffixes = group === undefined ? Object.values(GROUPS).flat() : GROUPS[group];
  return suffixes.map((suffix) => packageName(version, suffix)).sort();
}

/** Every file of a release. Without `isSigned`, as it is before the job with the key. */
export function expectedDesktopAssets(version, { isSigned = true } = {}) {
  return [...expectedDesktopPackages(version), ...Object.keys(FEEDS), ...(isSigned ? [SIGNED_LIST, SIGNATURE] : [])].sort();
}

function validateFeed(value, version, name, byName) {
  if (!value || value.version !== version || !Array.isArray(value.files) || !value.files.length || value.files.length > 8) throw new Error(`Invalid version/files in ${name}`);
  if (value.packages !== undefined) throw new Error(`Unexpected alternate package references in ${name}`);
  const required = FEEDS[name].map((suffix) => packageName(version, suffix)); const seen = new Set();
  for (const entry of value.files) {
    if (!entry || !required.includes(entry.url) || seen.has(entry.url)) throw new Error(`Unsafe/unexpected/duplicate reference in ${name}`);
    seen.add(entry.url);
    const actual = byName.get(entry.url);
    if (!Number.isSafeInteger(entry.size) || entry.size <= 0 || entry.size !== actual?.size || entry.sha512 !== actual.sha512) throw new Error(`Updater size/hash mismatch in ${name}: ${entry.url}`);
  }
  for (const installer of required) if (!seen.has(installer)) throw new Error(`Missing package reference in ${name}: ${installer}`);
  if (value.path !== required[0] || value.sha512 !== byName.get(value.path)?.sha512) throw new Error(`Legacy path/hash mismatch in ${name}`);
}

/** That the signature fits is for `veyvox-package sign` to see, which has the key. */
function validateSignedList(text, signature, version, byName) {
  const list = JSON.parse(text);
  if (list.version !== version || !Array.isArray(list.packages)) throw new Error('Invalid version/packages in the signed list');
  const names = list.packages.map((entry) => entry?.name).sort();
  if (JSON.stringify(names) !== JSON.stringify(expectedDesktopPackages(version))) throw new Error('The signed list does not name every package once');
  for (const { name, size, sha256 } of list.packages) {
    const actual = byName.get(name);
    if (size !== actual.size || sha256 !== actual.sha256) throw new Error(`Size/hash mismatch in the signed list: ${name}`);
  }
  if (!/^[A-Za-z0-9+/]{86}==\n?$/.test(signature)) throw new Error('The signature of the list is not one');
}

async function regularFile(folder, name) {
  const filename = path.join(folder, name); const stat = await fs.lstat(filename);
  if (stat.isSymbolicLink() || !stat.isFile()) throw new Error(`Artifact must be a regular file (no symlinks/directories): ${name}`);
  if (!stat.size) throw new Error(`Empty release asset: ${name}`);
  return filename;
}

/** Exactly these files, or none of them counts. */
async function scan(directory, expected) {
  const root = await fs.lstat(directory);
  if (!root.isDirectory() || root.isSymbolicLink()) throw new Error('Artifact root must be a regular directory, not a symlink');
  const files = new Map();
  for (const name of await fs.readdir(directory)) {
    const filename = await regularFile(directory, name);
    if (!expected.includes(name)) throw new Error(`Unexpected release asset: ${name}`);
    files.set(name, filename);
  }
  for (const name of expected) if (!files.has(name)) throw new Error(`Missing release asset: ${name}`);
  return files;
}

export async function hashReleaseFile(filename) {
  const before = await fs.stat(filename);
  const sha256 = createHash('sha256'); const sha512 = createHash('sha512'); let size = 0;
  for await (const bytes of createReadStream(filename)) { size += bytes.length; sha256.update(bytes); sha512.update(bytes); }
  const after = await fs.stat(filename);
  if (size !== before.size || before.size !== after.size || before.mtimeMs !== after.mtimeMs) throw new Error('Artifact changed while hashing');
  return { size, sha256: sha256.digest('hex'), sha512: sha512.digest('base64') };
}

export async function validateDesktopRelease(directory, version, { isSigned = true } = {}) {
  const expected = expectedDesktopAssets(version, { isSigned });
  const files = await scan(directory, expected);
  const assets = [];
  for (const name of expected) assets.push({ name, ...await hashReleaseFile(files.get(name)) });
  const byName = new Map(assets.map((asset) => [asset.name, asset]));
  const read = async (name) => {
    if (byName.get(name).size > MAX_LIST) throw new Error(`Oversized updater manifest: ${name}`);
    return fs.readFile(files.get(name), 'utf8');
  };
  for (const name of Object.keys(FEEDS)) validateFeed(readBuildYaml(await read(name)), version, name, byName);
  if (isSigned) validateSignedList(await read(SIGNED_LIST), await read(SIGNATURE), version, byName);
  return { assets };
}

/** Puts the packages of all build jobs into one new directory. The lists are written there afterwards. */
export async function assembleDesktopPackages(directory, destination, version) {
  checkVersion(version);
  const root = await fs.lstat(directory);
  if (!root.isDirectory() || root.isSymbolicLink()) throw new Error('Artifact root must be a regular directory, not a symlink');
  const found = (await fs.readdir(directory)).sort();
  if (JSON.stringify(found) !== JSON.stringify(Object.keys(GROUPS).sort())) throw new Error(`Expected the artifacts of all ${Object.keys(GROUPS).length} builds, found: ${found.join(', ')}`);
  const sources = [];
  for (const group of found) sources.push(...await scan(path.join(directory, group), expectedDesktopPackages(version, group)));
  await fs.mkdir(destination); // Exclusive: never silently replace a prior run.
  for (const [name, source] of sources) {
    const copy = path.join(destination, name);
    await fs.copyFile(source, copy, constants.COPYFILE_EXCL);
    if ((await hashReleaseFile(copy)).sha256 !== (await hashReleaseFile(source)).sha256) throw new Error('Artifact inventory changed during assembly');
  }
}

if (process.argv[1] && import.meta.url === pathToFileURL(path.resolve(process.argv[1])).href) {
  const { values } = parseArgs({ options: { directory: { type: 'string' }, version: { type: 'string' }, output: { type: 'string' }, assemble: { type: 'string' }, unsigned: { type: 'boolean' } }, strict: true, allowPositionals: false });
  if (!values.directory || Boolean(values.output) === Boolean(values.assemble)) throw new Error('Usage: --directory <dir> --version <version> (--assemble <new directory> | --output <new inventory> [--unsigned])');
  if (values.assemble) {
    await assembleDesktopPackages(values.directory, values.assemble, values.version);
    console.log(`Assembled the packages of ${values.version}`);
  } else {
    const inventory = await validateDesktopRelease(values.directory, values.version, { isSigned: !values.unsigned });
    await fs.writeFile(values.output, JSON.stringify(inventory, null, 2) + '\n', { flag: 'wx' });
    console.log(`Verified ${inventory.assets.length} desktop assets for ${values.version}`);
  }
}
