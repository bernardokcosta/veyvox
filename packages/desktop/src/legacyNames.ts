import path from 'path';

/**
 * Names this app had before it was called Veyvox. Installed apps, saved links
 * and servers with an older web client still use them, so they are read, moved
 * or accepted here and never given to anything new.
 *
 * Four places cannot import this file and repeat what they need: src/preload.ts
 * (a sandboxed preload cannot load modules), build/installer.nsh,
 * scripts/afterPack.js and electron-builder.yml. src/legacyNames.test.ts
 * compares them with this file.
 */
const OLD_NAME = 'Backspace Fork';

/** The program and its process, up to 1.18. */
export const OLD_EXECUTABLE = OLD_NAME;

/** Profile folders inside appData, the newest first. */
export const OLD_PROFILE_FOLDERS: readonly (readonly string[])[] = [[OLD_NAME], ['@backspace', 'desktop']];

/** The entry in the Windows list of programs started at login. */
export const OLD_LOGIN_ITEM = OLD_NAME;

/** The file in the Linux autostart folder. */
export const OLD_AUTOSTART_FILE = 'backspace-fork.desktop';

/** Where the Debian package kept the program, before and after 1.17. */
export const OLD_DEBIAN_EXECUTABLES: readonly string[] = [
  `/opt/${OLD_NAME}/${OLD_NAME}`,
  `/opt/Veyvox/${OLD_NAME}`,
];

/** Downloaded updates, in the cache folder of the system. */
export const OLD_UPDATER_CACHE = '@backspacedesktop-updater';

/** Managed installations set this variable; VEYVOX_URL wins when both are set. */
export const OLD_URL_VARIABLE = 'BACKSPACE_URL';

/**
 * Links shared before the new name use this scheme, and it is the only one a
 * web client from up to 1.16 understands, so the app also hands links over in it.
 */
export const OLD_LINK_SCHEME = 'backspace';

/** The app bundle a macOS user dragged into an applications folder. */
export function oldMacBundles(homeFolder: string): string[] {
  const bundle = `${OLD_NAME}.app`;
  return [path.posix.join('/Applications', bundle), path.posix.join(homeFolder, 'Applications', bundle)];
}
