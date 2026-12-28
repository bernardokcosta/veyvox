// Which versions Veyvox releases, and what they are to Android.

/** `1.19.0`, or `1.19.0-beta-1` for a version some people try before it. */
const RELEASE = /^(\d+)\.(\d+)\.(\d+)(?:-beta-([1-9]\d*))?$/;
const HIGHEST_BETA = 55;

export function isReleaseVersion(version) {
  return RELEASE.test(version);
}

/**
 * The number Android compares versions by: one byte for each part. A beta has no room of
 * its own there, so it takes a number between the versions before and the one it leads to,
 * which only works for `x.y.0`: 1.19.0-beta-1 is what 1.18.201 would be.
 */
export function androidVersionCode(version) {
  const match = RELEASE.exec(version);
  const [major, minor, patch, beta] = (match ?? []).slice(1).map((part) => (part === undefined ? undefined : Number(part)));
  if (!match || Math.max(major, minor, patch) > 255) {
    throw new Error(`Not a version for an APK: ${version}. Its three numbers go up to 255.`);
  }

  const code = 0x01000000 | (major << 16) | (minor << 8) | patch;
  if (beta === undefined) {
    return code;
  }
  if (patch !== 0 || beta > HIGHEST_BETA) {
    throw new Error(`No room for ${version}: betas are for x.y.0, up to beta-${HIGHEST_BETA}.`);
  }
  return code - HIGHEST_BETA - 1 + beta;
}
