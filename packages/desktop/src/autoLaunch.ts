import fs from 'fs';
import path from 'path';
import { APP_NAME } from './identity';
import { OLD_AUTOSTART_FILE, OLD_DEBIAN_EXECUTABLES, OLD_EXECUTABLE, OLD_LOGIN_ITEM } from './legacyNames';

/** Where the Debian package keeps the program. */
export const DEBIAN_EXECUTABLE = '/opt/Veyvox/veyvox';

const AUTOSTART_FILE = 'veyvox.desktop';

/**
 * Whether a login-item arg list asks for a hidden launch (`--hidden`).
 *
 * Note: this is write-path only now. main.ts used to read it back from
 * `launchItems[].args` on Windows, but Electron never parses `args` back
 * there (verified on Electron 45: always `[]`), so the registry entry's
 * `--hidden` is write-only and the disk cache is the source of truth.
 * Kept (and tested) as the one definition of the flag's spelling.
 */
export function deriveStartMinimizedFromArgs(args: string[] | undefined): boolean {
  if (!args) return false;
  return args.includes('--hidden');
}

/**
 * Extracts the executable path from a freedesktop .desktop file's Exec= line.
 * Handles double-quoted paths (which may contain spaces). Ignores commented
 * lines (leading #). Returns null if no Exec= line is present or parseable.
 *
 * Decode the two escaping layers used by our writer; never execute this token.
 */
export function parseExecPathFromDesktopFile(content: string): string | null {
  const lines = content.split(/\r?\n/);
  for (const raw of lines) {
    const line = raw.trim();
    if (!line || line.startsWith('#')) continue;
    if (!line.startsWith('Exec=')) continue;
    const value = line.slice('Exec='.length).replace(/\\([\\strn])/g, (_match, escaped: string) => ({ '\\': '\\', s: ' ', t: '\t', r: '\r', n: '\n' })[escaped] ?? escaped);
    if (!value) continue;
    if (value.startsWith('"')) {
      const match = /^"((?:\\.|[^"\\])*)"(?:\s|$)/.exec(value);
      if (!match) return null;
      const extracted = match[1]!.replace(/\\(["`$\\])/g, '$1').replaceAll('%%', '%');
      return extracted === '' ? null : extracted;
    }
    const sp = value.indexOf(' ');
    return sp === -1 ? value : value.slice(0, sp);
  }
  return null;
}

/**
 * Returns true iff the existing autostart entry's recorded executable path differs
 * from the current AppImage path (i.e., the AppImage moved and the entry is stale).
 *
 * A missing recorded path (recordedExecPath === null, i.e. the .desktop file does
 * not exist) is intentionally treated as "do nothing" — it represents the user
 * disabling autostart via their desktop environment's startup manager or removing
 * the file manually. Re-creating it would override OS-level user intent, which is
 * exactly the bug class this whole refactor exists to fix.
 */
export function shouldReapplyAppImage(
  currentAppImagePath: string | null,
  recordedExecPath: string | null,
): boolean {
  if (!currentAppImagePath) return false;
  if (!recordedExecPath) return false;
  return currentAppImagePath !== recordedExecPath;
}

/** Refresh only an enabled entry of this app, never an unrelated command. */
export function shouldRefreshLinuxAutoLaunch(currentPath: string, entry: string | null): boolean {
  if (!linuxAutoLaunchEnabled(entry)) return false;
  const recordedPath = parseExecPathFromDesktopFile(entry!);
  if (!shouldReapplyAppImage(currentPath, recordedPath)) return false;
  if (currentPath === DEBIAN_EXECUTABLE && OLD_DEBIAN_EXECUTABLES.includes(recordedPath ?? '')) return true;
  // Asset names were Backspace-Fork-* up to 1.16.
  const brandedAppImage = /(?:^|\/)(?:Veyvox|Backspace[ -]Fork)(?:[- .][^/]*)?\.AppImage$/;
  return brandedAppImage.test(currentPath) && brandedAppImage.test(recordedPath ?? '');
}

export function linuxAutoLaunchEnabled(entry: string | null): boolean {
  return entry !== null && !/^\s*(?:Hidden\s*=\s*true|X-GNOME-Autostart-enabled\s*=\s*false)\s*$/mi.test(entry)
    && parseExecPathFromDesktopFile(entry) !== null;
}

/** The one autostart file this app owns, inside the user's configuration folder. */
export function linuxAutoLaunchPath(configDir: string): string {
  return path.join(configDir, 'autostart', AUTOSTART_FILE);
}

/**
 * Gives the entry of an earlier version its new file name. The content moves
 * unchanged, so an entry the desktop switched off stays switched off.
 */
export function renameLinuxAutoLaunchEntry(configDir: string): void {
  const current = linuxAutoLaunchPath(configDir);
  const old = path.join(path.dirname(current), OLD_AUTOSTART_FILE);
  if (!fs.existsSync(old)) {
    return;
  }

  if (fs.existsSync(current)) {
    // Two entries would start the app twice, and the switch only knows one.
    fs.rmSync(old);
  } else {
    fs.renameSync(old, current);
  }
}

/** The parts of Electron's `app` a Windows login item needs. */
export interface LoginItemApp {
  getLoginItemSettings(options: { path: string }): {
    launchItems: { name: string; path: string; args: string[]; scope: string; enabled: boolean }[];
  };
  setLoginItemSettings(settings: {
    openAtLogin: boolean; enabled?: boolean; path?: string; args?: string[]; name: string;
  }): void;
}

/**
 * Renames the entry an earlier version left in the Windows list of programs
 * started at login. Switched off in Task Manager, it stays switched off.
 *
 * The installer already points the entry at the new program. The folders are
 * only searched for an entry it did not reach, such as one of another user.
 */
export function renameWindowsLoginItem(app: LoginItemApp, executable: string, startMinimized: boolean): void {
  const folder = path.win32.dirname(executable);
  const oldExecutable = `${OLD_EXECUTABLE}.exe`;
  const candidates = [
    executable,
    path.win32.join(folder, oldExecutable),
    path.win32.join(path.win32.dirname(folder), OLD_EXECUTABLE, oldExecutable),
  ];

  for (const candidate of candidates) {
    const old = app.getLoginItemSettings({ path: candidate }).launchItems
      .find((item) => item.name === OLD_LOGIN_ITEM && item.scope === 'user');
    if (!old) {
      continue;
    }

    // Written before the old one is removed: interrupted, this runs again.
    app.setLoginItemSettings({
      openAtLogin: true,
      enabled: old.enabled,
      path: executable,
      args: startMinimized ? ['--hidden'] : [],
      name: APP_NAME,
    });
    app.setLoginItemSettings({ openAtLogin: false, name: OLD_LOGIN_ITEM });
    return;
  }
}

/** Electron 45's Linux login-item implementation is a no-op, so explicit
 * toggles and the guarded refresh write the autostart file themselves.
 */
export function linuxAutoLaunchEntry(executable: string, startMinimized: boolean): string {
  if (!executable.startsWith('/') || /[\u0000-\u001f\u007f]/.test(executable)) throw new Error('Invalid autostart executable');
  const quoted = `"${executable.replaceAll('%', '%%').replace(/["`$\\]/g, '\\$&')}"`.replaceAll('\\', '\\\\');
  return `[Desktop Entry]\nType=Application\nName=Veyvox\nExec=${quoted}${startMinimized ? ' --hidden' : ''}\nX-GNOME-Autostart-enabled=true\n`;
}
