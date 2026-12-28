/** Destructive OS acceptance is opt-in and restricted to disposable hosted VMs.
 * Never import this module to perform an install; only the guarded CLI does so.
 */
import fs from 'node:fs/promises';
import path from 'node:path';
import os from 'node:os';
import http from 'node:http';
import { createHash } from 'node:crypto';
import { spawn, execFileSync } from 'node:child_process';
import { parseArgs } from 'node:util';
import { pathToFileURL } from 'node:url';
import { createRequire } from 'node:module';

export function requireDisposableRunner(env, platform = process.platform) {
  const names = { win32: 'Windows', darwin: 'macOS', linux: 'Linux' };
  if (env.GITHUB_ACTIONS !== 'true' || env.RUNNER_ENVIRONMENT !== 'github-hosted'
    || env.VEYVOX_INSTALL_ACCEPTANCE !== '1' || !/^\d+$/.test(env.GITHUB_RUN_ID ?? '')
    || !env.RUNNER_TEMP || !env.GITHUB_WORKSPACE || env.RUNNER_OS !== names[platform]) {
    throw new Error('Installed acceptance runs only on disposable GitHub-hosted runners with explicit opt-in');
  }
}

/** What the installed app is called up to 1.18 and what the update makes of it. */
export const OLD_NAMES = Object.freeze({
  id: 'io.github.bernardokcosta.backspacefork', app: 'Backspace Fork', linuxExecutable: 'Backspace Fork',
  debianPackage: 'backspace-fork', autostartFile: 'backspace-fork.desktop', updaterCache: '@backspacedesktop-updater',
});
export const NEW_NAMES = Object.freeze({
  id: 'io.github.bernardokcosta.veyvox', app: 'Veyvox', linuxExecutable: 'veyvox',
  debianPackage: 'veyvox', autostartFile: 'veyvox.desktop', updaterCache: 'veyvox-updater',
});
const LINK_SCHEMES = ['veyvox', 'backspace'];

// Fixed available prior Veyvox release; no latest lookup or fallback. These
// eight digests were verified against the public installer bytes on 2026-11-10.
// Its installed names are the ones every version up to 1.18 has.
export const BASELINE_RELEASE = Object.freeze({ repository: 'bernardokcosta/veyvox', tag: 'v1.17.0', version: '1.17.0', prefix: 'Veyvox' });
export const BASELINES = Object.freeze({
  'win32-x64': ['win-x64.exe', 'af0a9e97d0c5b073f074c8ed0639517650dbdadaab1ca19c0a5005e4be815ff7'],
  'win32-arm64': ['win-arm64.exe', '47618274b4a724dcf901b9ad4c41450d28ea529f876b9a8d3b44007138707ed0'],
  'darwin-x64': ['mac-x64.dmg', 'b54563d74b9662ec1dc18028c904524173b67be7c84f536d615d77207802b882'],
  'darwin-arm64': ['mac-arm64.dmg', '893fd487634b80a8107d714ff07da2c15e3546d4ece2880fd0e14fd577e8e39b'],
  'linux-x64': ['linux-amd64.deb', '7572b3ef8c5bcb093202dfb5cab801bc2a6d43a6ffbd6257bae382e33c5c4df4'],
  'linux-arm64': ['linux-arm64.deb', '981e5a8da0e4332542e68cef18e312bcdd3a6d006db3d957d3472bb2bf99f803'],
});
export const APPIMAGES = {
  x64: ['linux-x86_64.AppImage', '43d6cf9b9ee8ab3d80faa2521a993af2d354e77d6eb371d6a5cc69e8f2e372d1'],
  arm64: ['linux-arm64.AppImage', 'ce1879b4a4d252e021707737461c49f876867be392d638e89d2c47434a817340'],
};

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

export function assertInstalledReport(report, phase, version, startup) {
  const checks = {
    ok: report?.ok === true, phase: report?.phase === phase, version: report?.version === version,
    token: report?.token === 'synthetic-session', language: report?.language === 'auto',
    pending: report?.pending === 'synthetic-pending', cookie: report?.cookie === 'synthetic-session',
    bridge: report?.bridge === true, oldBridge: report?.oldBridge === true,
    // Electron explicitly documents visible as the initial renderer state of a
    // show:false BrowserWindow. This is metadata, NOT an OS visibility assertion.
    documentVisibility: ['visible', 'hidden'].includes(report?.documentVisibility),
    startup: startup === undefined || (report?.startup?.openAtLogin === startup && report.startup.startMinimized === true),
  };
  const failed = Object.entries(checks).filter(([, passed]) => !passed).map(([name]) => name);
  // Fixed field names only: never log a token, cookie, body or arbitrary text.
  if (failed.length) throw new Error(`Installed ${phase} failed checks: ${failed.join(', ')}`);
}

// OS tools receive literal argv only. Do not route shell interpreters through
// this helper: doing so conflates their command strings with installer paths.
const run = (file, args, cwd) => execFileSync(file, args, { cwd, shell: false, encoding: 'utf8', timeout: 180_000, stdio: ['ignore', 'pipe', 'pipe'] }).trim();
const powershell = script => execFileSync('powershell.exe', ['-NoProfile', '-NonInteractive', '-Command', `$ErrorActionPreference='Stop'; ${script}`],
  { shell: false, encoding: 'utf8', timeout: 180_000, stdio: ['ignore', 'pipe', 'pipe'] }).trim();
const quotePS = value => `'${value.replaceAll("'", "''")}'`;
async function exists(file) { try { await fs.lstat(file); return true; } catch (error) { if (error.code === 'ENOENT') return false; throw error; } }

async function windowsIdentity(names) {
  return JSON.parse(powershell(`
    $entries = @(Get-ItemProperty 'HKCU:\\Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\*' |
      Where-Object { $_.DisplayName -match '^(Backspace Fork|Veyvox)( |$)' });
    if ($entries.Count -ne 1) { throw 'Expected one uninstall entry' };
    $entry = $entries[0];
    $location = (Get-ItemProperty ("HKCU:\\Software\\" + $entry.PSChildName)).InstallLocation;
    if (-not $location) { throw 'Missing installer InstallLocation' };
    $shell = New-Object -ComObject WScript.Shell;
    $roots = @([Environment]::GetFolderPath('Desktop'), [Environment]::GetFolderPath('StartMenu'));
    $explorer = New-Object -ComObject Shell.Application;
    $shortcuts = @($roots | ForEach-Object { Get-ChildItem $_ -Filter '*.lnk' -Recurse } |
      ForEach-Object { $link = $shell.CreateShortcut($_.FullName); if ($link.TargetPath -eq (Join-Path $location '${names.app}.exe')) {
        $item = $explorer.Namespace($_.DirectoryName).ParseName($_.Name);
        [pscustomobject]@{ name=$_.Name; aumid=$item.ExtendedProperty('System.AppUserModel.ID') }
      } });
    [pscustomobject]@{ id=$entry.PSChildName; location=$location; version=$entry.DisplayVersion; shortcuts=$shortcuts } | ConvertTo-Json -Compress
  `));
}

async function install(file, evidence, before) {
  const names = before ? NEW_NAMES : OLD_NAMES;
  if (process.platform === 'win32') {
    // The unchanged GUID selects the existing installation. Never force a /D
    // location. An update runs with what the updater passes while the app quits.
    const mode = before ? "'--updated','/S'" : "'/S','/currentuser'";
    powershell(`$p=Start-Process -FilePath ${quotePS(file)} -ArgumentList ${mode} -Wait -PassThru; if ($p.ExitCode -ne 0) { throw 'NSIS failed' }`);
    const identity = await windowsIdentity(names);
    if (before) {
      if (identity.id !== before.id || identity.location !== updatedWindowsLocation(before.location)) throw new Error('NSIS created a different installation');
      if (await exists(path.join(before.location, `${OLD_NAMES.app}.exe`))) throw new Error('The old program survived the update');
      if (identity.shortcuts.length !== before.shortcuts.length) throw new Error('Missing or duplicated shortcut');
    }
    if (!identity.shortcuts.length || identity.shortcuts.some(link => link.name !== `${NEW_NAMES.app}.lnk` || link.aumid !== names.id)) throw new Error('Unexpected shortcut name or AUMID');
    return { identity, executable: path.join(identity.location, `${names.app}.exe`), resources: path.join(identity.location, 'resources') };
  }
  if (process.platform === 'darwin') {
    const mount = await fs.mkdtemp(path.join(evidence, 'mount-'));
    run('hdiutil', ['attach', '-readonly', '-nobrowse', '-mountpoint', mount, file]);
    const destination = path.join(os.homedir(), 'Applications', `${names.app}.app`);
    try {
      const source = path.join(mount, `${names.app}.app`);
      const plist = JSON.parse(run('plutil', ['-convert', 'json', '-o', '-', path.join(source, 'Contents/Info.plist')]));
      if (plist.CFBundleIdentifier !== names.id || plist.CFBundleName !== names.app
        || plist.CFBundleDisplayName !== NEW_NAMES.app) throw new Error('Unexpected macOS bundle names');
      const schemes = plist.CFBundleURLTypes?.flatMap(type => type.CFBundleURLSchemes ?? []) ?? [];
      for (const scheme of LINK_SCHEMES) if (!schemes.includes(scheme)) throw new Error('Missing macOS protocol registration');
      await fs.mkdir(path.dirname(destination), { recursive: true });
      if (await exists(destination)) throw new Error('Refusing existing macOS app');
      // The user deletes the old bundle; while it is there, the app says so in a dialog.
      if (before) await fs.rename(before.location, path.join(evidence, 'baseline-bundle.app'));
      run('ditto', [source, destination]);
      run('codesign', ['--verify', '--deep', '--strict', destination]);
      const { default: macSigning } = await import('../packages/desktop/scripts/macSign.js');
      macSigning.verifyMacHelperLayout(destination);
      return { identity: { id: plist.CFBundleIdentifier, location: destination, version: plist.CFBundleShortVersionString },
        executable: path.join(destination, 'Contents/MacOS', names.app), resources: path.join(destination, 'Contents/Resources') };
    } finally { run('hdiutil', ['detach', mount]); }
  }
  const identity = run('dpkg-deb', ['-f', file, 'Package']);
  if (identity !== names.debianPackage) throw new Error('Unexpected Debian package name');
  // The updater of the baseline runs dpkg itself, so the replacement has to work without apt.
  run('sudo', before ? ['dpkg', '-i', file] : ['apt-get', 'install', '-y', file]);
  const files = run('dpkg-query', ['-L', identity]).split('\n');
  const executable = `/opt/${NEW_NAMES.app}/${names.linuxExecutable}`;
  const desktops = files.filter(name => /^\/usr\/share\/applications\/[^/]+\.desktop$/.test(name));
  if (!files.includes(executable) || desktops.length !== 1) throw new Error('Unexpected Debian program or desktop file');
  const desktop = await fs.readFile(desktops[0], 'utf8');
  for (const scheme of LINK_SCHEMES) if (!desktop.includes(`x-scheme-handler/${scheme}`)) throw new Error('Missing Linux protocol registration');
  if (before) {
    if (debianStatus(OLD_NAMES.debianPackage) === 'installed') throw new Error('The old Debian package survived the update');
    if (path.basename(desktops[0]) !== `${NEW_NAMES.id}.desktop`) throw new Error('The desktop file does not have the id of the window');
    // The old updater starts this path again, and an old autostart entry names it.
    if (await fs.realpath(before.location) !== executable) throw new Error('The old program path does not start the new program');
  }
  return { identity: { id: identity, location: executable, desktop: desktops[0], version: run('dpkg-query', ['-W', '-f=${Version}', identity]) },
    executable, resources: path.join(path.dirname(executable), 'resources') };
}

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

const RUN_KEY = 'HKCU:\\Software\\Microsoft\\Windows\\CurrentVersion\\Run';
const STARTUP_APPROVED_KEY = 'HKCU:\\Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\StartupApproved\\Run';

/**
 * Links and the login entry start this program. The entry has its old name until
 * the updated app has run once, because the installer only changes its target.
 */
function verifyWindowsRegistrations(installed, entryName, startup) {
  if (process.platform !== 'win32') return;
  for (const scheme of LINK_SCHEMES) {
    const command = powershell(`(Get-Item ${quotePS(`HKCU:\\Software\\Classes\\${scheme}\\shell\\open\\command`)}).GetValue('')`);
    if (!command.includes(installed.executable)) throw new Error('Protocol points at a different executable');
  }
  const entries = JSON.parse(powershell(`$run=Get-ItemProperty '${RUN_KEY}'; ConvertTo-Json -Compress @{ old=$run.'${OLD_NAMES.app}'; current=$run.'${NEW_NAMES.app}' }`));
  const command = entryName === NEW_NAMES.app ? entries.current : entries.old;
  if (!command?.includes(installed.executable) || !command.includes('--hidden')) throw new Error('Startup executable/hidden argument was not preserved');
  if (entries.old && entries.current) throw new Error('The app would start twice at login');
  if (!startup) {
    const disabled = powershell(`(Get-ItemProperty '${STARTUP_APPROVED_KEY}').'${entryName}'[0]`);
    if (disabled !== '3') throw new Error('OS-disabled startup was re-enabled');
  }
}

/** The switch in Task Manager. */
function disableWindowsStartup(entryName) {
  powershell(`$key='${STARTUP_APPROVED_KEY}'; New-Item $key -Force | Out-Null; New-ItemProperty $key -Name '${entryName}' -PropertyType Binary -Value ([byte[]](3,0,0,0,0,0,0,0,0,0,0,0)) -Force | Out-Null`);
}

function appDataPath() {
  if (process.platform === 'win32') return process.env.APPDATA;
  if (process.platform === 'darwin') return path.join(os.homedir(), 'Library/Application Support');
  return process.env.XDG_CONFIG_HOME || path.join(os.homedir(), '.config');
}

export function assertCookieProtectionUnchanged(baseline, candidate) {
  if (!['plaintext', 'encrypted'].includes(baseline) || baseline !== candidate) throw new Error('Cookie protection differs from the measured baseline');
}

export function assertCookieStorageRow(row, protection, platform = process.platform) {
  if (!row || typeof row.value !== 'string' || !ArrayBuffer.isView(row.encrypted_value)) throw new Error('Persistent fixture cookie is missing');
  const encrypted = Buffer.from(row.encrypted_value);
  if (protection === 'plaintext') {
    if (row.value !== 'synthetic-session' || encrypted.length !== 0) throw new Error('Cookie storage differs from the plaintext baseline');
    return;
  }
  if (protection !== 'encrypted' || row.value !== '' || !encrypted.length) throw new Error('Cookie encryption was not established');
  if (platform === 'linux' && encrypted.subarray(0, 3).toString() !== 'v11') throw new Error('Linux cookie is not protected by the OS keyring');
}

async function readCookieProtection(binary) {
  // Reuse the existing pinned reader; never flip a fuse or infer protection from
  // the display name. Installed jobs install existing dependencies without scripts.
  const require = createRequire(new URL('../packages/desktop/package.json', import.meta.url));
  const { getCurrentFuseWire, FuseV1Options, FuseState } = require('@electron/fuses');
  const wire = await getCurrentFuseWire(binary);
  const state = wire[FuseV1Options.EnableCookieEncryption];
  if (state === FuseState.ENABLE) return 'encrypted';
  if (state === FuseState.DISABLE) return 'plaintext';
  throw new Error('Unsupported cookie-protection fuse state');
}

async function verifyCookieStorage(profile, protection) {
  const { DatabaseSync } = await import('node:sqlite');
  const file = (await exists(path.join(profile, 'Network/Cookies'))) ? path.join(profile, 'Network/Cookies') : path.join(profile, 'Cookies');
  const db = new DatabaseSync(file, { readOnly: true });
  try {
    const row = db.prepare("SELECT value, encrypted_value FROM cookies WHERE name='session' AND host_key='127.0.0.1'").get();
    assertCookieStorageRow(row, protection);
  } finally { db.close(); }
}

export function summarizeMacTermination(report, pid) {
  if (!Number.isInteger(pid) || report?.pid !== pid || !report.termination) return null;
  const { namespace, code } = report.termination;
  return { namespace: ['CODESIGNING', 'SIGNAL', 'RUNNINGBOARD', 'DYLD', 'WATCHDOG'].includes(namespace) ? namespace : 'OTHER',
    code: Number.isSafeInteger(code) ? code : null };
}

async function ownMacTermination(pid) {
  if (process.platform !== 'darwin') return null;
  // Read only this disposable app's crash files, never emit crash text, paths,
  // stacks, register values, arbitrary strings or another process's evidence.
  const directory = path.join(os.homedir(), 'Library/Logs/DiagnosticReports');
  let files;
  try { files = await fs.readdir(directory); } catch { return null; }
  const own = [OLD_NAMES.app, NEW_NAMES.app].map(name => `${name}-`);
  for (const file of files.filter(name => own.some(prefix => name.startsWith(prefix)) && name.endsWith('.ips')).sort().reverse()) {
    try {
      const info = await fs.stat(path.join(directory, file));
      if (info.size > 2_000_000) continue;
      const text = await fs.readFile(path.join(directory, file), 'utf8');
      const report = JSON.parse(text.slice(text.indexOf('\n') + 1));
      const summary = summarizeMacTermination(report, pid);
      if (summary) return summary;
    } catch { /* A report may not be available yet; absence is not a pass. */ }
  }
  return null;
}

async function launchAndVerify(installed, phase, version, state, evidence) {
  state.phase = phase; state.version = version;
  console.log(JSON.stringify({ acceptancePhase: phase, status: 'starting', version }));
  let timer, child;
  const log = await fs.open(path.join(evidence, `${phase}.log`), 'wx');
  try {
    const report = new Promise((resolve, reject) => {
      state.report = { resolve, reject };
    });
    const env = { ...process.env, ...installed.env };
    // Never override the production profile or the saved server.
    delete env.VEYVOX_URL; delete env.BACKSPACE_URL; delete env.ELECTRON_RUN_AS_NODE;
    for (const name of Object.keys(env)) if (/(?:TOKEN|SECRET|PASSWORD|PRIVATE_KEY)/i.test(name)) delete env[name];
    child = spawn(installed.executable, ['--hidden', `--proxy-server=${state.origin}`, '--proxy-bypass-list=127.0.0.1'],
      { env, stdio: ['ignore', log.fd, log.fd], windowsHide: true });
    const exit = new Promise((resolve, reject) => { child.once('error', reject); child.once('exit', (code, signal) => code === 0 ? resolve()
      : reject(new Error(`Installed ${phase} process exit code=${Number.isInteger(code) ? code : 'none'} signal=${/^SIG[A-Z0-9]+$/.test(signal ?? '') ? signal : 'none'}`))); });
    const result = await Promise.race([Promise.all([report, exit]).then(([value]) => value),
      new Promise((_, reject) => { timer = setTimeout(() => reject(new Error(`Installed ${phase} report/clean quit timed out`)), 45_000); })]);
    clearTimeout(timer);
    console.log(JSON.stringify({ acceptancePhase: phase, status: 'passed', version }));
    return result;
  } catch (error) {
    const termination = await ownMacTermination(child?.pid);
    if (termination) console.error(JSON.stringify({ acceptancePhase: phase, macTermination: termination }));
    throw error;
  } finally {
    clearTimeout(timer); state.report = null;
    if (child?.pid && child.exitCode === null && child.signalCode === null) {
      // Only the exact process tree started by this harness, never a name glob.
      if (process.platform === 'win32') run('taskkill.exe', ['/PID', String(child.pid), '/T', '/F']);
      else child.kill('SIGKILL');
    }
    await log.close();
  }
}

export async function verifyInstalledUpdate(args) {
  requireDisposableRunner(process.env); // Must precede argument parsing/IO/OS changes.
  const { values } = parseArgs({ args, options: { directory: { type: 'string' } }, strict: true, allowPositionals: false });
  if (!values.directory) throw new Error('Missing candidate --directory');
  const baseline = BASELINES[`${process.platform}-${process.arch}`];
  if (!baseline) throw new Error('No matching native baseline');
  const evidence = await fs.mkdtemp(path.join(process.env.RUNNER_TEMP, 'veyvox-installed-'));
  const baselineName = `${BASELINE_RELEASE.prefix}-${BASELINE_RELEASE.version}-${baseline[0]}`;
  const version = JSON.parse(await fs.readFile(new URL('../packages/desktop/package.json', import.meta.url))).version;
  const candidate = path.resolve(values.directory, `Veyvox-${version}-${baseline[0]}`);
  await fs.access(candidate);
  const appData = appDataPath();
  if (!appData) throw new Error('Unknown OS appData');
  const oldProfile = path.join(appData, OLD_NAMES.app), profile = path.join(appData, NEW_NAMES.app);
  for (const file of [oldProfile, profile]) {
    if (await exists(file)) throw new Error('Refusing pre-existing profile on acceptance runner');
  }
  if (process.platform === 'win32') powershell(`if (@(Get-ItemProperty 'HKCU:\\Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\*' -ErrorAction SilentlyContinue | Where-Object { $_.DisplayName -match '^(Backspace Fork|Veyvox)( |$)' }).Count) { throw 'Refusing existing installation' }`);
  if (process.platform === 'linux' && [OLD_NAMES, NEW_NAMES].some(names => debianStatus(names.debianPackage) === 'installed')) throw new Error('Refusing existing Debian install');
  run('gh', ['release', 'download', BASELINE_RELEASE.tag, '--repo', BASELINE_RELEASE.repository, '--pattern', baselineName, '--dir', evidence]);
  const oldFile = path.join(evidence, baselineName);
  if (createHash('sha256').update(await fs.readFile(oldFile)).digest('hex') !== baseline[1]) throw new Error('Historical installer SHA-256 mismatch');
  const state = { phase: '', report: null, origin: '' };
  const html = await fs.readFile(new URL('./fixtures/installed-update.html', import.meta.url));
  const server = http.createServer(async (request, response) => {
    response.setHeader('Cache-Control', 'no-store');
    if (request.headers.host !== new URL(state.origin).host) { response.writeHead(403).end(); return; }
    if (request.method === 'GET' && request.url === '/') { response.setHeader('Content-Type', 'text/html'); response.end(html); return; }
    if (request.method === 'GET' && request.url === '/config') { response.setHeader('Content-Type', 'application/json'); response.end(JSON.stringify({ phase: state.phase, version: state.version, enableStartup: state.enableStartup, disableStartup: state.disableStartup })); return; }
    if (request.method !== 'POST' || request.url !== '/report' || request.headers.origin !== state.origin || !state.report) { response.writeHead(404).end(); return; }
    try {
      let size = 0; const chunks = [];
      for await (const chunk of request) { size += chunk.length; if (size > 8192) throw new Error('Oversized installed report'); chunks.push(chunk); }
      const report = JSON.parse(Buffer.concat(chunks).toString());
      assertInstalledReport(report, state.phase, state.version, state.startup);
      state.report.resolve(report); response.writeHead(204).end();
    } catch (error) { state.report?.reject(error); response.writeHead(400).end(); }
  });
  // A deny-only proxy: the app's Chromium network stack has no internet route
  // through this fixture. No update check/download is requested by the page.
  server.on('connect', (_request, socket) => socket.end('HTTP/1.1 403 Forbidden\r\n\r\n'));
  await new Promise(resolve => server.listen(0, '127.0.0.1', resolve));
  state.origin = `http://127.0.0.1:${server.address().port}`;
  try {
    await fs.mkdir(oldProfile, { recursive: true });
    await fs.writeFile(path.join(oldProfile, 'instance-url.json'), JSON.stringify({ url: state.origin }));
    await fs.writeFile(path.join(oldProfile, 'language.json'), '{"language":"auto"}');
    const old = await install(oldFile, evidence);
    const baselineProtection = await readCookieProtection(old.executable);
    if (old.identity.version !== BASELINE_RELEASE.version) throw new Error('Wrong installed baseline version');
    const cacheName = async installed => /^updaterCacheDirName:\s*['"]?([^'"\s]+)['"]?\s*$/m
      .exec(await fs.readFile(path.join(installed.resources, 'app-update.yml'), 'utf8'))?.[1];
    if (await cacheName(old) !== OLD_NAMES.updaterCache) throw new Error('Unexpected baseline updater cache');
    state.enableStartup = process.platform !== 'linux';
    state.startup = process.platform === 'linux' ? undefined : true;
    const results = [await launchAndVerify(old, 'seed', BASELINE_RELEASE.version, state, evidence)];
    verifyWindowsRegistrations(old, OLD_NAMES.app, true);
    await verifyCookieStorage(oldProfile, baselineProtection);
    state.enableStartup = false;
    const oldLinuxEntry = path.join(appData, 'autostart', OLD_NAMES.autostartFile);
    const linuxEntry = path.join(appData, 'autostart', NEW_NAMES.autostartFile);
    if (process.platform === 'linux') {
      // Seed an existing OS-owned enabled entry directly to exercise path refresh
      // independently of the baseline's settings UI. Never reseed the candidate.
      await fs.mkdir(path.dirname(oldLinuxEntry), { recursive: true });
      if (await exists(oldLinuxEntry)) throw new Error('Unexpected Linux startup entry');
      await fs.writeFile(oldLinuxEntry, `[Desktop Entry]\nType=Application\nName=Veyvox\nExec="${old.executable}" --hidden\n`);
      await fs.writeFile(path.join(oldProfile, 'auto-launch.json'), '{"openAtLogin":true,"startMinimized":true}');
    }
    const current = await install(candidate, evidence, old.identity);
    // Before the updated app has run: the computer may restart first.
    verifyWindowsRegistrations(current, OLD_NAMES.app, true);
    const candidateProtection = await readCookieProtection(current.executable);
    assertCookieProtectionUnchanged(baselineProtection, candidateProtection);
    if (current.identity.version !== installedVersion(version) || await cacheName(current) !== NEW_NAMES.updaterCache) throw new Error('Candidate version/cache mismatch');
    state.startup = true;
    for (const phase of ['upgrade', 'repeat']) {
      if (phase === 'repeat') {
        state.startup = false;
        if (process.platform === 'win32') {
          disableWindowsStartup(NEW_NAMES.app);
        } else if (process.platform === 'linux') {
          if (await exists(oldLinuxEntry)) throw new Error('The old Linux startup entry survived');
          const entry = await fs.readFile(linuxEntry, 'utf8');
          if (!entry.includes(`Exec="${current.executable}" --hidden`)) throw new Error('Enabled Linux entry did not refresh to the installed path');
          await fs.writeFile(linuxEntry, 'Hidden=true\n' + entry);
        } else {
          // On macOS use the real ServiceManagement bridge to disable the item;
          // repeat then proves startup does not reapply the stale disk setting.
          state.disableStartup = true;
          results.push(await launchAndVerify(current, 'disable', version, state, evidence));
          state.disableStartup = false;
        }
      }
      results.push(await launchAndVerify(current, phase, version, state, evidence));
      verifyWindowsRegistrations(current, NEW_NAMES.app, state.startup);
      await verifyCookieStorage(profile, candidateProtection);
      if (JSON.parse(await fs.readFile(path.join(profile, 'instance-url.json'))).url !== state.origin
        || JSON.parse(await fs.readFile(path.join(profile, 'language.json'))).language !== 'auto'
        || await exists(oldProfile)) throw new Error('The profile did not move completely');
    }
    if (process.platform === 'linux') {
      const [suffix, digest] = APPIMAGES[process.arch];
      const name = `${BASELINE_RELEASE.prefix}-${BASELINE_RELEASE.version}-${suffix}`;
      run('gh', ['release', 'download', BASELINE_RELEASE.tag, '--repo', BASELINE_RELEASE.repository, '--pattern', name, '--dir', evidence]);
      const oldImage = path.join(evidence, name), newImage = path.resolve(values.directory, `Veyvox-${version}-${suffix}`);
      if (createHash('sha256').update(await fs.readFile(oldImage)).digest('hex') !== digest) throw new Error('Historical AppImage SHA-256 mismatch');
      for (const file of [oldImage, newImage]) await fs.chmod(file, 0o755);
      for (const [image, expected, label, names] of [[oldImage, baselineProtection, 'baseline', OLD_NAMES], [newImage, candidateProtection, 'candidate', NEW_NAMES]]) {
        const extracted = await fs.mkdtemp(path.join(evidence, `appimage-${label}-`));
        // Read an unmodified extracted binary. This executes only the AppImage
        // packaging runtime, not the application, on the already guarded VM.
        run(image, ['--appimage-extract'], extracted);
        assertCookieProtectionUnchanged(expected, await readCookieProtection(path.join(extracted, 'squashfs-root', names.linuxExecutable)));
      }
      // Give the old AppImage the profile and the switched-off entry under the names it knows.
      await fs.rename(profile, oldProfile);
      await fs.rename(linuxEntry, oldLinuxEntry);
      state.startup = false; // The existing OS-disabled entry must stay disabled.
      results.push(await launchAndVerify({ executable: oldImage, env: { APPIMAGE_EXTRACT_AND_RUN: '1' } }, 'appimage-seed', BASELINE_RELEASE.version, state, evidence));
      for (const phase of ['appimage-upgrade', 'appimage-repeat']) {
        state.startup = false;
        results.push(await launchAndVerify({ executable: newImage, env: { APPIMAGE_EXTRACT_AND_RUN: '1' } }, phase, version, state, evidence));
        await verifyCookieStorage(profile, candidateProtection);
      }
      if (await exists(oldProfile) || await exists(oldLinuxEntry)) throw new Error('The AppImage left the old profile or startup entry');
      if (!(await fs.readFile(linuxEntry, 'utf8')).startsWith('Hidden=true\n')) throw new Error('Disabled Linux entry was re-enabled');
    }
    const report = { status: 'passed', platform: process.platform, arch: process.arch, baselineSha256: baseline[1],
      baselineRelease: BASELINE_RELEASE, baseline: old.identity, candidate: current.identity,
      cookieProtection: { baseline: baselineProtection, candidate: candidateProtection, unchanged: true },
      cookiePersistenceVerified: true, encryptedCookie: baselineProtection === 'encrypted', results,
      limitations: ['Synthetic session only; not a live user login. Startup preferences/command arguments are checked, not a real reboot/login or OS-window visibility. Renderer document visibility is metadata only.', 'Linux baseline enabled autostart entry is seeded at the OS file boundary.', `Measures the update from ${BASELINE_RELEASE.version}, which has the installed names of every version up to 1.18.`] };
    await fs.writeFile(path.resolve(values.directory, `installed-${process.platform}-${process.arch}.json`), JSON.stringify(report, null, 2));
    console.log(JSON.stringify({ status: 'passed', evidence, platform: process.platform, arch: process.arch, cookieProtection: report.cookieProtection }));
  } finally { server.closeAllConnections(); await new Promise(resolve => server.close(resolve)); }
}

if (process.argv[1] && import.meta.url === pathToFileURL(path.resolve(process.argv[1])).href) {
  verifyInstalledUpdate(process.argv.slice(2)).catch(error => { console.error(error.message); process.exitCode = 1; });
}
