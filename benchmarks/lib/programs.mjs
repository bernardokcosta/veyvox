// The programs that are measured, as they were built for a release.
import { execFile, spawn } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import { promisify } from 'node:util';

const run = promisify(execFile);
export const ROOT = path.resolve(import.meta.dirname, '../..');
const LARGEST_ANSWER = 256 * 1024 * 1024;

/** A path somebody set. It is said from where they are, and programs start in other directories. */
function setPath(name) {
  const value = process.env[name];
  return value && path.resolve(value);
}

/** `BENCH_PROGRAMS` names another directory, such as the one of another version. */
function find(name) {
  const directory = setPath('BENCH_PROGRAMS') ?? path.join(process.env.CARGO_TARGET_DIR ?? path.join(ROOT, 'target'), 'release');
  const file = path.join(directory, process.platform === 'win32' ? `${name}.exe` : name);
  if (!fs.existsSync(file)) {
    throw new Error(`${file} is not there. Build it with \`cargo build --release --locked -p veyvox --bin veyvox --example benchmark\`, `
      + 'and `-p veyvox-media` for calls.');
  }
  return file;
}

export const serverProgram = () => find('veyvox');
export const helperProgram = () => setPath('BENCH_HELPER') ?? find('examples/benchmark');
export const mediaProgram = () => setPath('MEDIA_PROGRAM') ?? find('veyvox-media');

/** What `crates/server/examples/benchmark` answers. */
export async function askHelper(args, secret) {
  const { stdout } = await run(helperProgram(), args.map(String), {
    env: { ...process.env, JWT_SECRET: secret }, maxBuffer: LARGEST_ANSWER,
  });
  return JSON.parse(stdout);
}

/** Starts a program and waits until it says something. */
export async function startAndWait(program, args, options = {}) {
  const child = spawn(program, args.map(String), { stdio: ['ignore', 'pipe', 'inherit'], ...options });
  await new Promise((resolve, reject) => {
    child.stdout.once('data', resolve);
    child.once('error', reject);
    child.once('exit', (code) => reject(new Error(`${path.basename(program)} ended with ${code}`)));
  });
  return child;
}

export async function stop(child) {
  if (!child || child.exitCode !== null || child.signalCode !== null) return;
  const ended = new Promise((resolve) => { child.once('exit', resolve); });
  child.kill();
  await ended;
}

/**
 * Runs a command where `veyvox-media` runs. On Windows that is inside WSL, which
 * `BENCH_MEDIA_SHELL` says how to reach: `wsl.exe -d Ubuntu --`.
 */
export async function besideMedia(script) {
  const [program, ...args] = [...(process.env.BENCH_MEDIA_SHELL?.split(' ') ?? []), 'sh', '-c', script];
  const { stdout } = await run(program, args);
  return stdout;
}
