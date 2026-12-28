import { afterEach, describe, expect, it, vi } from 'vitest';
import fs from 'fs';
import os from 'os';
import path from 'path';
import { initializeUserData, type MigrationHost } from './userDataMigration';

const directories: string[] = [];
afterEach(() => {
  vi.restoreAllMocks();
  for (const directory of directories.splice(0)) fs.rmSync(directory, { recursive: true, force: true });
});

/** An empty appData folder. */
function appData(): string {
  const directory = fs.mkdtempSync(path.join(os.tmpdir(), 'veyvox-startup-'));
  directories.push(directory);
  return directory;
}

function seedProfile(root: string, folders: string[], session: string): string {
  const profile = path.join(root, ...folders);
  fs.mkdirSync(profile, { recursive: true });
  fs.writeFileSync(path.join(profile, 'Cookies'), session);
  return profile;
}

function start(root: string, host?: MigrationHost, isPackaged = true): ReturnType<typeof initializeUserData> {
  return initializeUserData({ isPackaged, setName: vi.fn(), getPath: () => root }, host);
}

function sessionIn(root: string): string {
  return fs.readFileSync(path.join(root, 'Veyvox', 'Cookies'), 'utf8');
}

/** A host where the old app holds its profile until `runningPolls` checks have passed. */
function hostWithOldApp(runningPolls: number): MigrationHost & { slept: number } {
  let checks = 0;
  const host = {
    platform: 'linux' as const,
    slept: 0,
    processName: (pid: number) => (pid === 4242 && checks++ < runningPolls ? 'Backspace Fork\n' : null),
    sleep: (milliseconds: number) => { host.slept += milliseconds; },
  };
  return host;
}

function lockProfile(profile: string, target = 'host-4242'): void {
  // A real lock is a dangling link, which Windows refuses to create without a privilege.
  const readlink = fs.readlinkSync;
  vi.spyOn(fs, 'readlinkSync').mockImplementation(((file: fs.PathLike) =>
    (String(file) === path.join(profile, 'SingletonLock') ? target : readlink(file))) as typeof fs.readlinkSync);
}

describe('the profile an installed app starts with', () => {
  it('is named before any profile path is resolved', () => {
    const root = appData();
    const calls: string[] = [];
    const result = initializeUserData({
      isPackaged: true,
      setName: (name) => { calls.push(`name:${name}`); },
      getPath: (name) => { calls.push(`path:${name}`); return root; },
    });
    expect(calls).toEqual(['name:Veyvox', 'path:appData']);
    expect(result).toEqual({ kind: 'no-op', reason: 'old-missing' });
    expect(fs.readdirSync(root)).toEqual([]);
  });

  it('comes from the app as it was called up to 1.18', () => {
    const root = appData();
    const old = seedProfile(root, ['Backspace Fork'], 'signed-in');
    expect(start(root)).toEqual({ kind: 'migrated', from: old, to: path.join(root, 'Veyvox') });
    expect(sessionIn(root)).toBe('signed-in');
    expect(fs.existsSync(old)).toBe(false);
    expect(start(root)).toEqual({ kind: 'no-op', reason: 'new-populated' });
    expect(sessionIn(root)).toBe('signed-in');
  });

  it('comes from the first folder the app used, when that is the only one', () => {
    const root = appData();
    seedProfile(root, ['@backspace', 'desktop'], 'signed-in');
    expect(start(root).kind).toBe('migrated');
    expect(sessionIn(root)).toBe('signed-in');
    expect(fs.existsSync(path.join(root, '@backspace'))).toBe(false);
  });

  it('is the newest one when several are left', () => {
    const root = appData();
    const oldest = seedProfile(root, ['@backspace', 'desktop'], 'oldest');
    seedProfile(root, ['Backspace Fork'], 'newest');
    expect(start(root).kind).toBe('migrated');
    expect(sessionIn(root)).toBe('newest');
    expect(fs.readFileSync(path.join(oldest, 'Cookies'), 'utf8')).toBe('oldest');
  });

  it('skips an empty folder of a newer version', () => {
    const root = appData();
    seedProfile(root, ['@backspace', 'desktop'], 'signed-in');
    fs.mkdirSync(path.join(root, 'Backspace Fork'));
    expect(start(root).kind).toBe('migrated');
    expect(sessionIn(root)).toBe('signed-in');
  });

  it('is never taken from the app this one was forked from', () => {
    const root = appData();
    const upstream = seedProfile(root, ['Backspace'], 'official');
    expect(start(root)).toEqual({ kind: 'no-op', reason: 'old-missing' });
    expect(fs.readFileSync(path.join(upstream, 'Cookies'), 'utf8')).toBe('official');
  });

  it('is refused when its path is not a folder', () => {
    const root = appData();
    fs.writeFileSync(path.join(root, 'Veyvox'), 'not-a-directory');
    expect(start(root).kind).toBe('failed');
  });

  it('is left alone by a run from the source tree', () => {
    const root = appData();
    const old = seedProfile(root, ['Backspace Fork'], 'signed-in');
    const setName = vi.fn();
    expect(initializeUserData({ isPackaged: false, setName, getPath: () => root }))
      .toEqual({ kind: 'no-op', reason: 'development' });
    expect(setName).toHaveBeenCalledExactlyOnceWith('Veyvox Dev');
    expect(fs.existsSync(path.join(old, 'Cookies'))).toBe(true);
    expect(fs.existsSync(path.join(root, 'Veyvox'))).toBe(false);
  });

  it('is settled before main reads anything from it', () => {
    const main = fs.readFileSync(path.join(__dirname, 'main.ts'), 'utf8');
    expect(main).toMatch(/profile\.kind === 'failed'[^}]*app\.exit\(1\)/);
    expect(main).toMatch(/profile\.kind === 'busy'(?:(?!else if)[\s\S])*app\.exit\(1\)/);
    expect(main.indexOf('initializeUserData(app)')).toBeLessThan(main.indexOf('new KeybindManager'));
  });
});

describe('the old app still running during the update', () => {
  it('is waited for, and its profile moves once it has closed', () => {
    const root = appData();
    lockProfile(seedProfile(root, ['Backspace Fork'], 'signed-in'));
    const host = hostWithOldApp(3);
    expect(start(root, host).kind).toBe('migrated');
    expect(host.slept).toBe(750);
    expect(sessionIn(root)).toBe('signed-in');
  });

  it('keeps its profile when it does not close', () => {
    const root = appData();
    const old = seedProfile(root, ['Backspace Fork'], 'signed-in');
    lockProfile(old);
    const host = hostWithOldApp(Number.POSITIVE_INFINITY);
    expect(start(root, host)).toEqual({ kind: 'busy', from: old });
    expect(host.slept).toBe(15_000);
    expect(fs.readFileSync(path.join(old, 'Cookies'), 'utf8')).toBe('signed-in');
    expect(fs.existsSync(path.join(root, 'Veyvox'))).toBe(false);
  });

  it('does not count when only its lock is left from a crash', () => {
    const root = appData();
    lockProfile(seedProfile(root, ['Backspace Fork'], 'signed-in'));
    const reused = { ...hostWithOldApp(0), processName: () => 'some-other-program' };
    expect(start(root, reused).kind).toBe('migrated');
    expect(reused.slept).toBe(0);
  });

  it('does not count when its lock cannot be understood', () => {
    const root = appData();
    lockProfile(seedProfile(root, ['Backspace Fork'], 'signed-in'), 'not a lock');
    expect(start(root, { ...hostWithOldApp(0), processName: () => 'Backspace Fork' }).kind).toBe('migrated');
  });

  it.each(['EPERM', 'EBUSY'])('shows on Windows as %s for its open files', (code) => {
    const root = appData();
    seedProfile(root, ['Backspace Fork'], 'signed-in');
    const rename = fs.renameSync;
    let refusals = 2;
    vi.spyOn(fs, 'renameSync').mockImplementation((from, to) => {
      if (refusals-- > 0) {
        throw Object.assign(new Error('In use'), { code });
      }
      return rename(from, to);
    });
    const host = { ...hostWithOldApp(0), platform: 'win32' as const, slept: 0, sleep: vi.fn() };
    expect(start(root, host).kind).toBe('migrated');
    expect(host.sleep).toHaveBeenCalledTimes(2);
    expect(sessionIn(root)).toBe('signed-in');
  });

  it('is not the explanation for a refused rename anywhere else', () => {
    const root = appData();
    seedProfile(root, ['Backspace Fork'], 'signed-in');
    vi.spyOn(fs, 'renameSync').mockImplementation(() => { throw Object.assign(new Error('Denied'), { code: 'EPERM' }); });
    const host = hostWithOldApp(0);
    expect(start(root, host).kind).toBe('failed');
    expect(host.slept).toBe(0);
  });
});
