import fs from 'fs';
import { execFileSync } from 'child_process';
import path from 'path';
import { APP_NAME, DEVELOPMENT_NAME } from './identity';
import { OLD_PROFILE_FOLDERS } from './legacyNames';

/** The updated app can start while the old one is still closing. */
const OLD_APP_EXIT_TIMEOUT_MS = 15_000;
const OLD_APP_POLL_MS = 250;

export type MigrationResult =
  | { kind: 'no-op'; reason: 'old-missing' | 'new-populated' | 'development' }
  | { kind: 'migrated'; from: string; to: string }
  | { kind: 'busy'; from: string }
  | { kind: 'failed'; error: Error };

export interface MigrationOptions {
  oldDir: string;
  newDir: string;
  /** Removed too when moving the profile leaves it empty. */
  emptyParent?: string;
}

/** What the migration asks of the system, replaced in tests. */
export interface MigrationHost {
  platform: NodeJS.Platform;
  processName(pid: number): string | null;
  sleep(milliseconds: number): void;
}

const systemHost: MigrationHost = {
  platform: process.platform,
  processName(pid) {
    try {
      return process.platform === 'linux'
        ? fs.readFileSync(`/proc/${pid}/comm`, 'utf8')
        : execFileSync('/bin/ps', ['-p', String(pid), '-o', 'comm='], { encoding: 'utf8' });
    } catch {
      return null;
    }
  },
  // The profile folder has to be settled before Electron starts, so there is
  // nothing else this process could do meanwhile.
  sleep(milliseconds) {
    Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, milliseconds);
  },
};

function dirExists(dir: string): boolean {
  try {
    if (!fs.statSync(dir).isDirectory()) throw new Error('Profile path is not a directory');
    return true;
  } catch (error) {
    if ((error as NodeJS.ErrnoException).code === 'ENOENT') return false;
    throw error;
  }
}

function isEmpty(dir: string): boolean {
  return fs.readdirSync(dir).length === 0;
}

function copyDirRecursive(src: string, dest: string): void {
  fs.mkdirSync(dest, { recursive: true });
  for (const entry of fs.readdirSync(src, { withFileTypes: true })) {
    const s = path.join(src, entry.name);
    const d = path.join(dest, entry.name);
    if (entry.isDirectory()) {
      copyDirRecursive(s, d);
    } else if (entry.isSymbolicLink()) {
      fs.symlinkSync(fs.readlinkSync(s), d);
    } else {
      fs.copyFileSync(s, d, fs.constants.COPYFILE_EXCL);
    }
  }
}

/**
 * Whether the old app is using this profile. On Windows its open files make the
 * rename fail instead, so nothing has to be asked there.
 */
function isInUse(profile: string, host: MigrationHost): boolean {
  if (host.platform === 'win32') {
    return false;
  }

  let lock: string;
  try {
    // Chromium's lock is a link named after its owner: `<host name>-<process id>`.
    lock = fs.readlinkSync(path.join(profile, 'SingletonLock'));
  } catch {
    return false;
  }

  // After a crash the link stays, and its process id can belong to anything.
  const pid = Number(lock.slice(lock.lastIndexOf('-') + 1));
  return Number.isSafeInteger(pid) && pid > 0 && /backspace/i.test(host.processName(pid) ?? '');
}

function isSharingViolation(error: unknown, host: MigrationHost): boolean {
  const code = (error as NodeJS.ErrnoException).code;
  return host.platform === 'win32' && (code === 'EPERM' || code === 'EBUSY');
}

/** Copies to the other volume, and shows the copy under its name once it is complete. */
function copyProfile(oldDir: string, newDir: string): void {
  const staging = fs.mkdtempSync(`${newDir}.migrating-`);
  try {
    copyDirRecursive(oldDir, staging);
    if (dirExists(newDir)) throw new Error('Profile destination appeared during migration');
    fs.renameSync(staging, newDir);
  } catch (error) {
    try { fs.rmSync(staging, { recursive: true, force: true }); } catch { /* A leftover staging directory is never selected as userData. */ }
    throw error;
  }
  // The original stays as a safety copy. The populated destination wins on
  // every later start; the two are never merged.
}

export function migrateUserData(opts: MigrationOptions, host: MigrationHost = systemHost): MigrationResult {
  const { oldDir, newDir, emptyParent } = opts;

  try {
    const destinationExists = dirExists(newDir);
    if (destinationExists && !isEmpty(newDir)) {
      return { kind: 'no-op', reason: 'new-populated' };
    }
    // Reading the source also refuses a profile that exists but is unreadable.
    if (!dirExists(oldDir) || isEmpty(oldDir)) {
      return { kind: 'no-op', reason: 'old-missing' };
    }
    if (isInUse(oldDir, host)) {
      return { kind: 'busy', from: oldDir };
    }

    if (destinationExists) {
      fs.rmdirSync(newDir);
    }
    fs.mkdirSync(path.dirname(newDir), { recursive: true });

    try {
      fs.renameSync(oldDir, newDir);
    } catch (error) {
      if (isSharingViolation(error, host)) {
        return { kind: 'busy', from: oldDir };
      }
      if ((error as NodeJS.ErrnoException).code !== 'EXDEV') {
        throw error;
      }
      copyProfile(oldDir, newDir);
    }

    if (emptyParent) {
      try {
        fs.rmdirSync(emptyParent);
      } catch {
        // Something else is in it.
      }
    }

    return { kind: 'migrated', from: oldDir, to: newDir };
  } catch (err) {
    return { kind: 'failed', error: err instanceof Error ? err : new Error(String(err)) };
  }
}

/** Moves the newest profile the app had under an earlier name. */
function moveNewestProfile(appDataDir: string, host: MigrationHost): MigrationResult {
  const newDir = path.join(appDataDir, APP_NAME);
  for (const folders of OLD_PROFILE_FOLDERS) {
    const result = migrateUserData({
      oldDir: path.join(appDataDir, ...folders),
      newDir,
      emptyParent: folders.length > 1 ? path.join(appDataDir, ...folders.slice(0, -1)) : undefined,
    }, host);
    if (result.kind !== 'no-op' || result.reason !== 'old-missing') {
      return result;
    }
  }
  return { kind: 'no-op', reason: 'old-missing' };
}

/** Names the app and brings its profile over, before anything reads a profile path. */
export function initializeUserData(app: {
  isPackaged: boolean;
  setName(name: string): void;
  getPath(name: 'appData'): string;
}, host: MigrationHost = systemHost): MigrationResult {
  try {
    if (!app.isPackaged) {
      // Started from the source tree next to an installed app: taking its
      // profile, or filling the folder it will move to, would sign it out.
      app.setName(DEVELOPMENT_NAME);
      return { kind: 'no-op', reason: 'development' };
    }

    app.setName(APP_NAME);
    const appDataDir = app.getPath('appData');

    let result = moveNewestProfile(appDataDir, host);
    for (let waited = 0; result.kind === 'busy' && waited < OLD_APP_EXIT_TIMEOUT_MS; waited += OLD_APP_POLL_MS) {
      host.sleep(OLD_APP_POLL_MS);
      result = moveNewestProfile(appDataDir, host);
    }
    return result;
  } catch (error) {
    return { kind: 'failed', error: error instanceof Error ? error : new Error(String(error)) };
  }
}
