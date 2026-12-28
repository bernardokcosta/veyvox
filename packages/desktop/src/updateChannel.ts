/**
 * Every build follows the published stable releases, whatever its own version.
 *
 * electron-updater turns pre-releases on by itself for a build such as
 * 1.19.0-beta-1 and then only considers releases of the same channel, `beta-1`,
 * so that build would never be offered 1.19.0. With them off it asks GitHub for
 * the latest release, which is never a pre-release: a stable build does not see
 * a beta, and a beta is offered the next stable version. An older stable
 * version is not offered, because downgrades stay off.
 */
export function followStableReleases(updater: { allowPrerelease: boolean; allowDowngrade: boolean }): void {
  updater.allowPrerelease = false;
  updater.allowDowngrade = false;
}
