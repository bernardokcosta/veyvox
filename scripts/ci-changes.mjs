// Says which of the long jobs of CI a pull request needs, as outputs of a step.
//
// Usage: node scripts/ci-changes.mjs <base commit>     without one, all of them
import { execFileSync } from 'node:child_process';
import { pathToFileURL } from 'node:url';

const CI = String.raw`\.github/workflows/ci\.yml$|scripts/ci-changes\.mjs$`;
const NEEDS = {
  media: String.raw`crates/(domain|link|media|protocol)/|Cargo\.|rust-toolchain\.toml$`,
  image: String.raw`crates/|packages/(shared|web)/|patches/|Cargo\.|rust-toolchain\.toml$|(package|pnpm-lock|pnpm-workspace)\.|Dockerfile$|\.dockerignore$|docker-|update\.sh$|scripts/check-(image|i18n)|scripts/i18n`,
  windows: String.raw`packages/desktop/|pnpm-lock\.yaml$|\.github/workflows/native-sdr-capture\.yml$`,
  android: String.raw`crates/(android|audio|call|call-host|client|domain|game-link|images|java|link|locale|native|old-app|package|pages|protocol|rtc|ui|video|voice)/|vendor/|Cargo\.|rust-toolchain\.toml$|\.github/workflows/mobile-android\.yml$`,
};

/** Which jobs these files are for. `undefined` is not knowing them. */
export function jobsFor(files) {
  return Object.fromEntries(Object.entries(NEEDS).map(([job, paths]) => {
    const pattern = new RegExp(`^(?:${paths}|${CI})`);
    return [job, files === undefined || files.some((file) => pattern.test(file))];
  }));
}

if (import.meta.url === pathToFileURL(process.argv[1]).href) {
  const base = process.argv[2];
  const files = base
    ? execFileSync('git', ['diff', '--name-only', `${base}...HEAD`], { encoding: 'utf8' }).split('\n').filter(Boolean)
    : undefined;
  for (const [job, isNeeded] of Object.entries(jobsFor(files))) {
    console.log(`${job}=${isNeeded}`);
  }
}
