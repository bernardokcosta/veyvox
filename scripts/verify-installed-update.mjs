/** Installs a release of the app of Electron, lets a candidate of this app take its place as an
 * updater would, starts it, and removes it again. It changes the computer that it runs on, so it
 * refuses to run anywhere but on a machine of GitHub that is thrown away.
 */
import fs from 'node:fs/promises';
import path from 'node:path';
import os from 'node:os';
import { createHash } from 'node:crypto';
import { execFileSync } from 'node:child_process';
import { parseArgs } from 'node:util';
import { pathToFileURL } from 'node:url';

export function requireDisposableRunner(env, platform = process.platform) {
  const names = { win32: 'Windows', darwin: 'macOS', linux: 'Linux' };
  if (env.GITHUB_ACTIONS !== 'true' || env.RUNNER_ENVIRONMENT !== 'github-hosted'
    || env.VEYVOX_INSTALL_ACCEPTANCE !== '1' || !/^\d+$/.test(env.GITHUB_RUN_ID ?? '')
    || !env.RUNNER_TEMP || !env.GITHUB_WORKSPACE || env.RUNNER_OS !== names[platform]) {
    throw new Error('Installed acceptance runs only on disposable GitHub-hosted runners with explicit opt-in');
  }
}

/** What the installed app is called up to 1.18, and since then. */
export const OLD_NAMES = Object.freeze({
  id: 'io.github.bernardokcosta.backspacefork', app: 'Backspace Fork', linuxExecutable: 'Backspace Fork',
  debianPackage: 'backspace-fork', autostartFile: 'backspace-fork.desktop',
});
export const NEW_NAMES = Object.freeze({
  id: 'io.github.bernardokcosta.veyvox', app: 'Veyvox', linuxExecutable: 'veyvox',
  debianPackage: 'veyvox', autostartFile: 'veyvox.desktop',
});
const LINK_SCHEMES = ['veyvox', 'backspace'];
const REPOSITORY = 'bernardokcosta/veyvox';
const START_LIMIT = 90_000;

/**
 * The last stable release of the app of Electron, and its last one of all, which has the names of
 * today. The digests are those of the published files; there is no "latest" here.
 */
export const BASELINES = Object.freeze({
  '1.18.7': {
    names: OLD_NAMES,
    files: {
      'win-x64.exe': '7f843d3ed72e8d1a97da98c1417c3fb4dab1f07634e00e3674216cf7a8411613',
      'win-arm64.exe': '578df2ab031c979277ad577088a51108e07fb672f84564aef303beea2d4d3f0f',
      'mac-x64.dmg': '2aac183b97056e7a9cccc9a3c00a977f8be19fc241fba484aefd11a15bd6336d',
      'mac-arm64.dmg': '5a8837790bb8128b5aa0eb2d22a1ed25bc150277e92b3c4d945e12463d671f22',
      'linux-amd64.deb': '006c5146e7478216147a4ee774a06155cddf030084c21ba8c3dd784985f9f5cf',
      'linux-arm64.deb': 'ba593252f0b92b2bb7a290fee74c9eef5f7df97fbbacae2f1d0174db37cdaee0',
    },
  },
  '1.19.0-beta-2': {
    names: NEW_NAMES,
    files: {
      'win-x64.exe': '659075dafda4f5e08d629b8e01d16059067a11369a8734e5098d0a5f22944c8f',
      'win-arm64.exe': 'ba8cc2cd68c2f32c02af768d493170245c656f50dc96139bb88fc835315ed476',
      'mac-x64.dmg': 'dfafb61d1f7f836de4ed2c487ddd8cb1f30bfe3f1918d111cb915a09d65dd47d',
      'mac-arm64.dmg': 'b29df33ebe2a88f6ab62f31e2125833374f97417ec4cb54bedf2a56f6c66a45c',
      'linux-amd64.deb': '1744d7cc67d62592429c1cac8034ae1b62ba953b84c3c959e32e58c39e8c8918',
      'linux-arm64.deb': '939e424c507bba7e98143be27a517e374af1451af580fdd66954fa427b5b9562',
    },
  },
});

/** The package that is tried on a computer, by the end of its name. */
export function packageFor(platform, arch) {
  const suffix = {
    'win32-x64': 'win-x64.exe', 'win32-arm64': 'win-arm64.exe',
    'darwin-x64': 'mac-x64.dmg', 'darwin-arm64': 'mac-arm64.dmg',
    'linux-x64': 'linux-amd64.deb', 'linux-arm64': 'linux-arm64.deb',
  }[`${platform}-${arch}`];
  if (!suffix) throw new Error('No package for this computer');
  return suffix;
}

/**
 * The version the package manager reports. A Debian version cannot have a hyphen
 * there, and `~` sorts before nothing, so 1.19.0~beta~1 is older than 1.19.0.
 */
export function installedVersion(version, platform = process.platform) {
  return platform === 'linux' ? version.replaceAll('-', '~') : version;
}

/** A default folder gets the new name; one the user chose stays. */
export function updatedWindowsLocation(location) {
  const { dir, base } = path.win32.parse(location);
  return base === OLD_NAMES.app ? path.win32.join(dir, NEW_NAMES.app) : location;
}

// OS tools receive literal argv only. Do not route shell interpreters through
// this helper: doing so conflates their command strings with installer paths.
const run = (file, args, options = {}) => execFileSync(file, args, { shell: false, encoding: 'utf8', timeout: 180_000, stdio: ['ignore', 'pipe', 'pipe'], ...options }).trim();
const powershell = script => execFileSync('powershell.exe', ['-NoProfile', '-NonInteractive', '-Command', `$ErrorActionPreference='Stop'; ${script}`],
  { shell: false, encoding: 'utf8', timeout: 180_000, stdio: ['ignore', 'pipe', 'pipe'] }).trim();
const quotePS = value => `'${value.replaceAll("'", "''")}'`;
async function exists(file) { try { await fs.lstat(file); return true; } catch (error) { if (error.code === 'ENOENT') return false; throw error; } }

/** What Windows knows of the app: one entry at most, or something was installed twice. */
function windowsEntry() {
  return JSON.parse(powershell(`
    $entries = @(Get-ItemProperty 'HKCU:\\Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\*' -ErrorAction SilentlyContinue |
      Where-Object { $_.DisplayName -match '^(Backspace Fork|Veyvox)( |$)' });
    if ($entries.Count -gt 1) { throw 'The app is installed twice' };
    if ($entries.Count -eq 0) { 'null'; exit };
    $entry = $entries[0];
    $location = (Get-ItemProperty ("HKCU:\\Software\\" + $entry.PSChildName)).InstallLocation;
    if (-not $location) { throw 'Missing installer InstallLocation' };
    $shell = New-Object -ComObject WScript.Shell;
    $roots = @([Environment]::GetFolderPath('Desktop'), [Environment]::GetFolderPath('StartMenu'));
    $explorer = New-Object -ComObject Shell.Application;
    $shortcuts = @($roots | ForEach-Object { Get-ChildItem $_ -Filter '*.lnk' -Recurse } |
      ForEach-Object { $link = $shell.CreateShortcut($_.FullName); if ($link.TargetPath.StartsWith($location + '\\')) {
        $item = $explorer.Namespace($_.DirectoryName).ParseName($_.Name);
        [pscustomobject]@{ name=$_.Name; target=$link.TargetPath; aumid=$item.ExtendedProperty('System.AppUserModel.ID') }
      } });
    [pscustomobject]@{ id=$entry.PSChildName; location=$location; version=$entry.DisplayVersion; uninstall=$entry.QuietUninstallString; shortcuts=$shortcuts } | ConvertTo-Json -Compress -Depth 4
  `));
}

/** The programs of an installation and how it is known. */
const windows = {
  install(file) {
    windows.setup(file, ["'/S'", "'/currentuser'"]);
    const entry = windowsEntry();
    return { ...entry, program: path.join(entry.location, `${OLD_NAMES.app}.exe`) };
  },
  /** The unchanged GUID selects the installation. This is what the updater passes while the app quits. */
  async replace(file, before) {
    windows.setup(file, ["'--updated'", "'/S'"]);
    const entry = windowsEntry();
    if (entry?.id !== before.id || entry.location !== updatedWindowsLocation(before.location)) throw new Error('The installer made a different installation');
    const program = path.join(entry.location, `${NEW_NAMES.app}.exe`);
    if (entry.shortcuts.length !== before.shortcuts.length || !entry.shortcuts.length) throw new Error('Missing or duplicated shortcut');
    for (const link of entry.shortcuts) {
      if (link.name !== `${NEW_NAMES.app}.lnk` || link.aumid !== NEW_NAMES.id || link.target !== program) throw new Error('Unexpected shortcut name, id or program');
    }
    for (const left of [before.program, path.join(entry.location, 'resources'), path.join(entry.location, 'ffmpeg.dll')]) {
      if (left !== program && await exists(left)) throw new Error('Something of the old app survived the update');
    }
    return { ...entry, program, engine: path.join(entry.location, 'veyvox-call.exe') };
  },
  setup(file, args) {
    powershell(`$p=Start-Process -FilePath ${quotePS(file)} -ArgumentList ${args.join(',')} -Wait -PassThru; if ($p.ExitCode -ne 0) { throw 'The installer failed' }`);
  },
  async remove(app) {
    const uninstaller = path.join(app.location, `Uninstall ${NEW_NAMES.app}.exe`);
    if (app.uninstall !== `"${uninstaller}" /currentuser /S`) throw new Error('Unexpected command to uninstall');
    // It runs as a copy of itself, which -Wait follows.
    powershell(`Start-Process -FilePath ${quotePS(uninstaller)} -ArgumentList '/currentuser','/S' -Wait`);
    for (let attempt = 0; attempt < 60 && await exists(app.location); attempt++) await new Promise(resolve => setTimeout(resolve, 500));
    if (windowsEntry() !== null || await exists(app.location)) throw new Error('The uninstaller left something');
  },
  appData: () => process.env.APPDATA,
  settings: appData => path.join(appData, NEW_NAMES.app, 'config', 'settings.json'),
};

const mac = {
  async put(file, names, evidence) {
    const mount = await fs.mkdtemp(path.join(evidence, 'mount-'));
    run('hdiutil', ['attach', '-readonly', '-nobrowse', '-mountpoint', mount, file]);
    const location = path.join(os.homedir(), 'Applications', `${names.app}.app`);
    try {
      const source = path.join(mount, `${names.app}.app`);
      const plist = JSON.parse(run('plutil', ['-convert', 'json', '-o', '-', path.join(source, 'Contents/Info.plist')]));
      if (plist.CFBundleIdentifier !== names.id) throw new Error('Unexpected macOS bundle id');
      const schemes = plist.CFBundleURLTypes?.flatMap(type => type.CFBundleURLSchemes ?? []) ?? [];
      for (const scheme of LINK_SCHEMES) if (!schemes.includes(scheme)) throw new Error('Missing macOS protocol registration');
      await fs.mkdir(path.dirname(location), { recursive: true });
      run('ditto', [source, location]);
      run('codesign', ['--verify', '--deep', '--strict', location]);
      const programs = path.join(location, 'Contents/MacOS');
      return { location, version: plist.CFBundleShortVersionString, program: path.join(programs, names.app), engine: path.join(programs, 'veyvox-call') };
    } finally { run('hdiutil', ['detach', mount]); }
  },
  install: (file, evidence, names) => mac.put(file, names, evidence),
  /** There is no updater: somebody removes the old app and drags the new one to its place. */
  async replace(file, before, evidence) {
    await fs.rm(before.location, { recursive: true });
    return mac.put(file, NEW_NAMES, evidence);
  },
  remove: app => fs.rm(app.location, { recursive: true }),
  appData: () => path.join(os.homedir(), 'Library/Application Support'),
  settings: appData => path.join(appData, NEW_NAMES.id, 'settings.json'),
};

/** What dpkg knows about a package, or an empty string for an unknown one. */
function debianStatus(name) {
  try {
    return run('dpkg-query', ['-W', '-f=${db:Status-Status}', name]);
  } catch (error) {
    // dpkg-query exits 1 for an unknown package. Other launch/OS errors must
    // remain fatal rather than being hidden by shell redirection/`|| true`.
    if (error.status !== 1) throw error;
    return '';
  }
}

const linux = {
  install(file, _evidence, names) {
    run('sudo', ['apt-get', 'install', '-y', file], { timeout: 600_000 });
    if (debianStatus(names.debianPackage) !== 'installed') throw new Error('Unexpected Debian package name');
    return { location: `/opt/${NEW_NAMES.app}/${names.linuxExecutable}`, version: linux.version(names.debianPackage) };
  },
  version: name => run('dpkg-query', ['-W', '-f=${Version}', name]),
  async replace(file, before) {
    // As the updater does it: dpkg first, and apt for what is missing then.
    try {
      run('sudo', ['dpkg', '-i', file]);
    } catch {
      run('sudo', ['apt-get', 'install', '-f', '-y'], { timeout: 600_000 });
    }
    const name = NEW_NAMES.debianPackage;
    if (debianStatus(name) !== 'installed') throw new Error('The package is not installed');
    if (debianStatus(OLD_NAMES.debianPackage) === 'installed') throw new Error('The old Debian package survived the update');
    const program = `/opt/${NEW_NAMES.app}/${NEW_NAMES.linuxExecutable}`;
    // The old updater starts this path again, and an old autostart entry names it.
    if (await fs.realpath(before.location) !== program) throw new Error('The old program path does not start the new program');
    if (await fs.realpath(`/usr/bin/${NEW_NAMES.linuxExecutable}`) !== program) throw new Error('The command does not start the new program');
    if (await exists(path.join(path.dirname(program), 'resources'))) throw new Error('Something of the old app survived the update');
    const desktop = await fs.readFile(`/usr/share/applications/${NEW_NAMES.id}.desktop`, 'utf8');
    for (const scheme of LINK_SCHEMES) if (!desktop.includes(`x-scheme-handler/${scheme}`)) throw new Error('Missing Linux protocol registration');
    return { location: program, version: linux.version(name), program, engine: path.join(path.dirname(program), 'veyvox-call') };
  },
  async remove(app) {
    run('sudo', ['apt-get', 'remove', '-y', NEW_NAMES.debianPackage]);
    if (await exists(path.dirname(app.program)) || await exists(`/usr/bin/${NEW_NAMES.linuxExecutable}`)) throw new Error('The package left something');
  },
  appData: () => process.env.XDG_CONFIG_HOME || path.join(os.homedir(), '.config'),
  settings: appData => path.join(appData, NEW_NAMES.linuxExecutable, 'settings.json'),
};

const SYSTEMS = { win32: windows, darwin: mac, linux };

/** Both programs start here, with every library they need, and end by themselves. */
function startOnce({ program, engine }) {
  const env = Object.fromEntries(Object.entries(process.env).filter(([name]) => !/(?:TOKEN|SECRET|PASSWORD|PRIVATE_KEY)/i.test(name)));
  // Nothing comes in, so there is nothing to do for it.
  run(engine, [], { env, timeout: START_LIMIT });
  run(program, ['--once'], { env, timeout: START_LIMIT });
}

/** Every file below a folder with its digest. */
async function digests(folder) {
  const files = {};
  for (const entry of await fs.readdir(folder, { withFileTypes: true, recursive: true })) {
    const file = path.join(entry.parentPath, entry.name);
    if (entry.isFile()) files[path.relative(folder, file)] = createHash('sha256').update(await fs.readFile(file)).digest('hex');
  }
  return files;
}

/** What the old app left: which server it was for, and what its pages kept. All of it is invented. */
export async function seedProfile(profile, { server = 'https://chat.example.com/' } = {}) {
  const pages = path.join(profile, 'Local Storage', 'leveldb');
  await fs.mkdir(pages, { recursive: true });
  await fs.writeFile(path.join(profile, 'instance-url.json'), JSON.stringify({ url: server }));
  await fs.writeFile(path.join(profile, 'language.json'), '{"language":"de"}');
  await fs.writeFile(path.join(pages, 'CURRENT'), 'MANIFEST-000004\n');
  const fixtures = new URL('../crates/old-app/fixtures/leveldb/', import.meta.url);
  for (const name of ['MANIFEST-000004', '000005.ldb', '000006.log']) {
    await fs.copyFile(new URL(`${name}.bin`, fixtures), path.join(pages, name));
  }
}

export async function verifyInstalledUpdate(args) {
  requireDisposableRunner(process.env); // Must precede argument parsing/IO/OS changes.
  const { values } = parseArgs({ args, options: { directory: { type: 'string' }, baseline: { type: 'string' } }, strict: true, allowPositionals: false });
  const baseline = Object.hasOwn(BASELINES, values.baseline ?? '') ? BASELINES[values.baseline] : undefined;
  if (!values.directory || !baseline) throw new Error(`Usage: --directory <packages> --baseline ${Object.keys(BASELINES).join('|')}`);
  const system = SYSTEMS[process.platform];
  const suffix = packageFor(process.platform, process.arch);
  const { version } = JSON.parse(await fs.readFile(new URL('../package.json', import.meta.url)));
  const candidate = path.resolve(values.directory, `Veyvox-${version}-${suffix}`);
  await fs.access(candidate);

  const appData = system.appData();
  const profile = path.join(appData, baseline.names.app);
  for (const file of [OLD_NAMES.app, NEW_NAMES.app].map(name => path.join(appData, name))) {
    if (await exists(file)) throw new Error('Refusing pre-existing profile on acceptance runner');
  }
  const evidence = await fs.mkdtemp(path.join(process.env.RUNNER_TEMP, 'veyvox-installed-'));
  const name = `Veyvox-${values.baseline}-${suffix}`;
  run('gh', ['release', 'download', `v${values.baseline}`, '--repo', REPOSITORY, '--pattern', name, '--dir', evidence], { timeout: 600_000 });
  const old = path.join(evidence, name);
  if (createHash('sha256').update(await fs.readFile(old)).digest('hex') !== baseline.files[suffix]) throw new Error('Historical installer SHA-256 mismatch');

  const before = await system.install(old, evidence, baseline.names);
  if (before.version !== installedVersion(values.baseline)) throw new Error('Wrong installed baseline version');
  if (process.platform === 'win32') before.program = path.join(before.location, `${baseline.names.app}.exe`);
  await seedProfile(profile);
  const kept = await digests(profile);

  const app = await system.replace(candidate, before, evidence);
  if (app.version !== installedVersion(version)) throw new Error('Wrong installed candidate version');
  startOnce(app);
  const settings = JSON.parse(await fs.readFile(system.settings(appData), 'utf8'));
  if (new URL(settings.server).host !== 'chat.example.com') throw new Error('The app did not take over the server of the old one');
  const now = await digests(profile);
  if (Object.entries(kept).some(([file, digest]) => now[file] !== digest)) throw new Error('The profile of the old app was changed');

  await system.remove(app);
  if (!await exists(system.settings(appData))) throw new Error('Removing the app removed what belongs to the person');
  console.log(JSON.stringify({ status: 'passed', platform: process.platform, arch: process.arch, baseline: values.baseline, candidate: version }));
}

if (process.argv[1] && import.meta.url === pathToFileURL(path.resolve(process.argv[1])).href) {
  verifyInstalledUpdate(process.argv.slice(2)).catch(error => { console.error(error.message); process.exitCode = 1; });
}
