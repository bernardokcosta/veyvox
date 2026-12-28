#!/usr/bin/env node
/**
 * Set the version in every package.json this repo releases in lockstep, and in the Rust
 * workspace, whose server says it in /api/instance/info and in `veyvox version`.
 *
 * Usage: node scripts/bump-version.mjs 1.0.3
 */
import { readFile, writeFile } from 'node:fs/promises';
import { readdirSync, existsSync } from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { isReleaseVersion } from './versions.mjs';

export const REPO_ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');

/** Directories that hold workspace packages, relative to the repo root. */
const PACKAGE_PARENTS = ['packages'];

/**
 * Find every package.json that carries the release version. They are found
 * rather than listed, so that a new package cannot be forgotten.
 */
export function findVersionedManifests(root = REPO_ROOT) {
  const found = ['package.json'];

  for (const parent of PACKAGE_PARENTS) {
    const parentDir = path.join(root, parent);
    if (!existsSync(parentDir)) continue;

    for (const entry of readdirSync(parentDir, { withFileTypes: true })) {
      if (!entry.isDirectory() || entry.name === 'node_modules') continue;
      // Return repository-relative paths with one spelling on every host.
      // path.join(root, relative) below still resolves these on Windows.
      const relative = path.posix.join(parent, entry.name, 'package.json');
      if (existsSync(path.join(root, relative))) found.push(relative);
    }
  }

  return found.sort();
}

/** Cargo.toml of the workspace with another version, which every crate of it has. */
export function withCargoVersion(manifest, version) {
  return manifest.replace(/(^\[workspace\.package\]\n(?:(?!\[).*\n)*?version = )"[^"]*"/m, `$1"${version}"`);
}

/** Cargo.lock with that version for our own crates, as Cargo would write it. */
export function withLockedVersion(lock, version) {
  return lock.replace(/^(name = "veyvox(?:-[\w-]+)?"\nversion = )"[^"]*"/gm, `$1"${version}"`);
}

async function main() {
  const next = process.argv[2];

  if (!next) {
    console.error('Usage: node scripts/bump-version.mjs <version>');
    process.exit(1);
  }

  if (!isReleaseVersion(next)) {
    console.error(`Not a release version: ${next}. Expected 1.0.3, or 1.1.0-beta-1.`);
    process.exit(1);
  }

  const manifests = findVersionedManifests();
  const pending = [];

  for (const relative of manifests) {
    const file = path.join(REPO_ROOT, relative);
    const raw = await readFile(file, 'utf8');

    // Rewrite the version line in place rather than reserialising the parsed
    // object. JSON.stringify would drop the file's existing indentation and
    // trailing newline, producing a diff that touches every line of every
    // manifest for a one-word change.
    const updated = raw.replace(
      /^(\s*"version"\s*:\s*)"[^"]*"/m,
      (_match, prefix) => `${prefix}"${next}"`,
    );

    if (updated === raw) {
      console.error(`No version field found in ${relative}. Nothing further was written.`);
      process.exit(1);
    }

    pending.push([file, updated, relative]);
  }

  for (const [relative, change] of [['Cargo.toml', withCargoVersion], ['Cargo.lock', withLockedVersion]]) {
    const file = path.join(REPO_ROOT, relative);
    const raw = await readFile(file, 'utf8');
    const newline = raw.includes('\r\n') ? '\r\n' : '\n';
    const updated = change(raw.replaceAll('\r\n', '\n'), next).replaceAll('\n', newline);

    if (updated === raw) {
      console.error(`No version of ours found in ${relative}. Nothing further was written.`);
      process.exit(1);
    }

    pending.push([file, updated, relative]);
  }

  // Validate-everything-first: every write below is already computed, so a
  // failure above leaves the tree untouched instead of half-bumped.
  const written = [];
  for (const [file, updated, relative] of pending) {
    await writeFile(file, updated);
    written.push(relative);
  }

  console.log(`Set version ${next} in:`);
  for (const relative of written) console.log(`  ${relative}`);
  console.log('\nNext: commit as chore/release-<version>, then tag and push.');
}

// Only run when invoked directly, so the consistency test can import the finder.
if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  await main();
}
