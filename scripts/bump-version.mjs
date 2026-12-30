#!/usr/bin/env node
/**
 * Set the version in package.json, and in the Rust workspace, whose server says it in /api/instance/info and in `veyvox version`.
 *
 * Usage: node scripts/bump-version.mjs 1.0.3
 */
import { readFile, writeFile } from 'node:fs/promises';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { isReleaseVersion } from './versions.mjs';

export const REPO_ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');

/** Files of JavaScript that carry the release version. */
const MANIFESTS = ['package.json'];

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

  const pending = [];

  for (const relative of MANIFESTS) {
    const file = path.join(REPO_ROOT, relative);
    const raw = await readFile(file, 'utf8');

    // Rewrite the version line in place rather than reserialising the parsed
    // object. JSON.stringify would drop the file's existing indentation and
    // trailing newline, producing a diff that touches every line of every
    // file for a one-word change.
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

// Only run when invoked directly, so that the test can import the rest.
if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  await main();
}
