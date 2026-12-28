import fs from 'fs';
import os from 'os';
import path from 'path';
import { afterEach, beforeEach, describe, it, expect } from 'vitest';
import {
  linuxAutoLaunchPath,
  renameLinuxAutoLaunchEntry,
  renameWindowsLoginItem,
  type LoginItemApp,
  deriveStartMinimizedFromArgs,
  parseExecPathFromDesktopFile,
  shouldReapplyAppImage,
  shouldRefreshLinuxAutoLaunch,
  linuxAutoLaunchEnabled,
  linuxAutoLaunchEntry,
} from './autoLaunch';

describe('deriveStartMinimizedFromArgs', () => {
  it('returns true when --hidden is present', () => {
    expect(deriveStartMinimizedFromArgs(['--hidden'])).toBe(true);
    expect(deriveStartMinimizedFromArgs(['--foo', '--hidden', '--bar'])).toBe(true);
  });
  it('returns false when --hidden is absent', () => {
    expect(deriveStartMinimizedFromArgs([])).toBe(false);
    expect(deriveStartMinimizedFromArgs(['--other'])).toBe(false);
  });
  it('handles undefined safely', () => {
    expect(deriveStartMinimizedFromArgs(undefined)).toBe(false);
  });
});

describe('parseExecPathFromDesktopFile', () => {
  it('extracts an unquoted path', () => {
    const content = [
      '[Desktop Entry]',
      'Type=Application',
      'Name=Example',
      'Exec=/opt/Example/example --hidden',
      'X-GNOME-Autostart-enabled=true',
    ].join('\n');
    expect(parseExecPathFromDesktopFile(content)).toBe('/opt/Example/example');
  });

  it('extracts a double-quoted path (handles spaces in path)', () => {
    const content = 'Exec="/home/user/Apps/Veyvox 1.0.AppImage" --hidden\n';
    expect(parseExecPathFromDesktopFile(content)).toBe('/home/user/Apps/Veyvox 1.0.AppImage');
  });

  it('returns null when no Exec= line is present', () => {
    expect(parseExecPathFromDesktopFile('[Desktop Entry]\nName=X\n')).toBeNull();
  });

  it('ignores commented Exec lines', () => {
    expect(parseExecPathFromDesktopFile('#Exec=/wrong\nExec=/right\n')).toBe('/right');
  });

  it('returns null on empty input', () => {
    expect(parseExecPathFromDesktopFile('')).toBeNull();
  });

  it('returns null on an empty quoted Exec= path', () => {
    expect(parseExecPathFromDesktopFile('Exec=""\n')).toBeNull();
  });

  it('handles CRLF line endings', () => {
    const content = '[Desktop Entry]\r\nExec=/opt/Example/example --hidden\r\n';
    expect(parseExecPathFromDesktopFile(content)).toBe('/opt/Example/example');
  });
});

describe('shouldReapplyAppImage', () => {
  it('returns true when AppImage path differs from recorded path', () => {
    expect(shouldReapplyAppImage('/home/u/Veyvox-2.0.AppImage', '/home/u/Veyvox-1.0.AppImage')).toBe(true);
  });
  it('returns false when paths match', () => {
    expect(shouldReapplyAppImage('/home/u/Veyvox-2.0.AppImage', '/home/u/Veyvox-2.0.AppImage')).toBe(false);
  });
  it('returns false when no recorded path exists — treat missing autostart entry as user-disabled', () => {
    // A missing .desktop file is a user signal (they disabled via their DE's startup manager
    // or removed it manually), not a stale-path-needs-refresh signal. The OS-authoritative
    // architecture must treat this as "OS state changed, do not override".
    expect(shouldReapplyAppImage('/home/u/Veyvox.AppImage', null)).toBe(false);
  });
  it('returns false when there is no current AppImage env (not in AppImage runtime)', () => {
    expect(shouldReapplyAppImage(null, '/anything')).toBe(false);
    expect(shouldReapplyAppImage(null, null)).toBe(false);
  });
});

describe('the login entry of a version with the old name on Linux', () => {
  let config: string;
  let autostart: string;
  beforeEach(() => {
    config = fs.mkdtempSync(path.join(os.tmpdir(), 'veyvox-autostart-'));
    autostart = path.join(config, 'autostart');
    fs.mkdirSync(autostart);
  });
  afterEach(() => { fs.rmSync(config, { recursive: true, force: true }); });

  it('gets the new file name and keeps its content, a switched-off one included', () => {
    const entry = 'X-GNOME-Autostart-enabled=false\nExec="/opt/Veyvox/Backspace Fork" --hidden\n';
    fs.writeFileSync(path.join(autostart, 'backspace-fork.desktop'), entry);
    renameLinuxAutoLaunchEntry(config);
    expect(fs.readdirSync(autostart)).toEqual(['veyvox.desktop']);
    expect(fs.readFileSync(linuxAutoLaunchPath(config), 'utf8')).toBe(entry);
  });

  it('gives way to an entry that already has the new name', () => {
    fs.writeFileSync(path.join(autostart, 'backspace-fork.desktop'), 'old');
    fs.writeFileSync(path.join(autostart, 'veyvox.desktop'), 'new');
    renameLinuxAutoLaunchEntry(config);
    expect(fs.readdirSync(autostart)).toEqual(['veyvox.desktop']);
    expect(fs.readFileSync(linuxAutoLaunchPath(config), 'utf8')).toBe('new');
  });

  it('is never created when there was none', () => {
    fs.writeFileSync(path.join(autostart, 'another.desktop'), 'other');
    renameLinuxAutoLaunchEntry(config);
    renameLinuxAutoLaunchEntry(path.join(config, 'missing'));
    expect(fs.readdirSync(autostart)).toEqual(['another.desktop']);
  });
});

describe('the login entry of a version with the old name on Windows', () => {
  const executable = 'C:\\Apps\\Veyvox\\Veyvox.exe';

  /** Windows' list, with Electron's rules for reading and writing it. */
  function loginItems(...entries: { name: string; path: string; enabled: boolean; scope?: string }[]) {
    const items = new Map(entries.map((entry) => [entry.name, { args: [] as string[], scope: 'user', ...entry }]));
    const app: LoginItemApp = {
      getLoginItemSettings: ({ path: wanted }) => ({ launchItems: [...items.values()].filter((item) => item.path === wanted) }),
      setLoginItemSettings: ({ openAtLogin, enabled = true, path: target = '', args = [], name }) => {
        if (openAtLogin) {
          items.set(name, { name, path: target, args, enabled, scope: 'user' });
        } else {
          items.delete(name);
        }
      },
    };
    return { app, items };
  }

  it.each([
    executable,
    'C:\\Apps\\Veyvox\\Backspace Fork.exe',
    'C:\\Apps\\Backspace Fork\\Backspace Fork.exe',
  ])('is renamed when it starts %s', (recorded) => {
    const { app, items } = loginItems({ name: 'Backspace Fork', path: recorded, enabled: true });
    renameWindowsLoginItem(app, executable, true);
    expect([...items.values()]).toEqual([{ name: 'Veyvox', path: executable, args: ['--hidden'], enabled: true, scope: 'user' }]);
  });

  it('stays switched off when Task Manager switched it off', () => {
    const { app, items } = loginItems({ name: 'Backspace Fork', path: executable, enabled: false });
    renameWindowsLoginItem(app, executable, false);
    expect([...items.values()]).toEqual([{ name: 'Veyvox', path: executable, args: [], enabled: false, scope: 'user' }]);
  });

  it('is never created when there was none, and entries of others stay', () => {
    const present = [
      { name: 'Veyvox', path: executable, enabled: false },
      { name: 'Backspace Fork', path: 'C:\\Elsewhere\\Backspace Fork.exe', enabled: true },
      { name: 'Somebody', path: executable, enabled: true },
    ];
    const { app, items } = loginItems(...present);
    const before = [...items.values()];
    renameWindowsLoginItem(app, executable, false);
    expect([...items.values()]).toEqual(before);
  });

  it('leaves an entry for everybody to the administrator', () => {
    const { app, items } = loginItems({ name: 'Backspace Fork', path: executable, enabled: true, scope: 'machine' });
    renameWindowsLoginItem(app, executable, false);
    expect([...items.keys()]).toEqual(['Backspace Fork']);
  });
});

describe('Linux install-path refresh', () => {
  it('serializes the owned entry safely and reads the OS enable/disable flags', () => {
    const entry = linuxAutoLaunchEntry('/opt/Veyvox/veyvox', true);
    expect(entry).toContain('Exec="/opt/Veyvox/veyvox" --hidden');
    expect(linuxAutoLaunchEnabled(entry)).toBe(true);
    expect(linuxAutoLaunchEnabled('Hidden=true\n' + entry)).toBe(false);
    expect(linuxAutoLaunchEnabled('X-GNOME-Autostart-enabled=false\n' + entry)).toBe(false);
    expect(linuxAutoLaunchEnabled(null)).toBe(false);
    const unusual = '/home/u/A"$%.AppImage';
    expect(parseExecPathFromDesktopFile(linuxAutoLaunchEntry(unusual, false))).toBe(unusual);
    expect(() => linuxAutoLaunchEntry('/tmp/a\nExec=evil', false)).toThrow();
  });
  it('refreshes the owned Debian paths and branded AppImage paths only', () => {
    expect(shouldRefreshLinuxAutoLaunch('/opt/Veyvox/veyvox', 'Exec="/opt/Backspace Fork/Backspace Fork" --hidden')).toBe(true);
    expect(shouldRefreshLinuxAutoLaunch('/opt/Veyvox/veyvox', 'Exec="/opt/Veyvox/Backspace Fork" --hidden')).toBe(true);
    expect(shouldRefreshLinuxAutoLaunch('/home/u/Veyvox-1.19.0-beta-1.AppImage', 'Exec=/home/u/Veyvox-Fork-1.16.8.AppImage')).toBe(true);
  });
  it('never recreates a disabled/missing entry or overwrites another executable', () => {
    expect(shouldRefreshLinuxAutoLaunch('/opt/Veyvox/veyvox', null)).toBe(false);
    expect(shouldRefreshLinuxAutoLaunch('/opt/Veyvox/veyvox', 'Exec="/opt/Veyvox/veyvox"')).toBe(false);
    expect(shouldRefreshLinuxAutoLaunch('/opt/Veyvox/veyvox', 'Exec=/usr/bin/another-app')).toBe(false);
    expect(shouldRefreshLinuxAutoLaunch('/home/u/Veyvox-1.17.0.AppImage', 'Exec=/home/u/Another.AppImage')).toBe(false);
    expect(shouldRefreshLinuxAutoLaunch('/opt/Veyvox/veyvox', 'Hidden=true\nExec="/opt/Backspace Fork/Backspace Fork"')).toBe(false);
    expect(shouldRefreshLinuxAutoLaunch('/opt/Veyvox/veyvox', 'X-GNOME-Autostart-enabled=false\nExec="/opt/Backspace Fork/Backspace Fork"')).toBe(false);
  });
});
