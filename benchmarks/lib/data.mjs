// Directories with synthetic data. Nothing here ever opens, changes or removes a
// directory that `prepare` did not make.
import { randomBytes } from 'node:crypto';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { askHelper } from './programs.mjs';

/** Says that a directory is ours, and who is in it. Holds sessions: it goes nowhere else. */
const MARK = 'benchmark.json';
const MADE_BY = 'veyvox benchmarks';
const OWNER_ONLY = 0o600;

export async function prepareData(directory, amount, ask = askHelper) {
  const target = path.resolve(directory);
  if (fs.existsSync(target)) throw new Error(`${target} exists already. Name a new directory: this only writes to its own.`);
  const secret = randomBytes(32).toString('hex');
  const made = await ask(['prepare', target, amount.people, amount.channels, amount.messages, amount.seed], secret);
  const data = { madeBy: MADE_BY, secret, amount, ...made };
  fs.writeFileSync(path.join(target, MARK), JSON.stringify(data), { mode: OWNER_ONLY });
  return data;
}

export function readData(directory) {
  const target = path.resolve(directory);
  const mark = path.join(target, MARK);
  if (!fs.existsSync(mark)) throw new Error(`${target} was not made by \`bench.mjs prepare\`. Benchmarks run on nothing else.`);
  const data = JSON.parse(fs.readFileSync(mark, 'utf8'));
  if (data.madeBy !== MADE_BY) throw new Error(`${mark} is not from the benchmarks`);
  return { ...data, directory: target };
}

/** A copy to write to, so that every run begins with the same data. */
export function copyData(data) {
  const directory = fs.mkdtempSync(path.join(os.tmpdir(), 'veyvox-benchmark-'));
  for (const name of fs.readdirSync(data.directory).filter((file) => file.startsWith('veyvox.db'))) {
    fs.copyFileSync(path.join(data.directory, name), path.join(directory, name));
  }
  return { directory, remove: () => fs.promises.rm(directory, { recursive: true, force: true, maxRetries: 20, retryDelay: 250 }) };
}

export function removeData(directory) {
  const { directory: target } = readData(directory);
  fs.rmSync(target, { recursive: true });
  return target;
}
