// Measures SQLite with the server's own schema and pragmas. See README.md.
//
//   node scripts/load/sqlite-bench.mjs [--messages 50000] [--inserts 2000] [--reads 1000] [--out <new dir>]
//
// The disk is what is being measured: --out picks the one to test. Without it
// the system's temporary directory is used and removed afterwards.
import { spawn } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import { performance } from 'node:perf_hooks';
import { setImmediate as yieldToEvents } from 'node:timers/promises';
import { messageText, openDisposable, readOptions, seedDataset, serverDir } from './disposable.mjs';

const options = readOptions({ messages: 50_000, inserts: 2000, reads: 1000 });
const target = await openDisposable(options.out);
const { raw, snowflake: { generateSnowflake } } = target;
const { userIds, channelIds } = seedDataset(target, { users: 50, channels: 5, messages: options.messages });

const round = value => Math.round(value * 1000) / 1000;
function summary(samples) {
  const sorted = [...samples].sort((a, b) => a - b);
  const at = share => round(sorted[Math.min(sorted.length - 1, Math.floor(sorted.length * share))] ?? 0);
  return { count: sorted.length, p50Ms: at(0.5), p95Ms: at(0.95), p99Ms: at(0.99), maxMs: at(1) };
}
const timed = action => { const start = performance.now(); action(); return performance.now() - start; };
const size = file => fs.existsSync(file) ? fs.statSync(file).size : 0;
const walFile = `${target.env.DB_PATH}-wal`;

const insert = raw.prepare('INSERT INTO messages (id, channel_id, user_id, content, created_at) VALUES (?, ?, ?, ?, ?)');
let inserted = 0;
let text = 0;
const random = () => ((text = (text + 7) % 100) / 100);
// One commit per message, as the server writes them.
const insertOne = () => timed(() => {
  insert.run(generateSnowflake(), channelIds[inserted % channelIds.length], userIds[inserted++ % userIds.length], messageText(random), Date.now());
});

let failed = false;
try {
  raw.pragma('wal_checkpoint(TRUNCATE)');
  const inserts = [];
  let walPeakBytes = 0;
  for (let n = 0; n < options.inserts; n++) {
    inserts.push(insertOne());
    walPeakBytes = Math.max(walPeakBytes, size(walFile));
  }

  const history = raw.prepare('SELECT * FROM messages WHERE channel_id = ? ORDER BY created_at DESC, id DESC LIMIT 50');
  const reads = Array.from({ length: options.reads }, (_, n) => timed(() => history.all(channelIds[n % channelIds.length])));

  const blocking = timed(() => target.backup.writeSnapshot(raw, 'manual'));

  // The scheduled backup: a child process copies while this one keeps writing.
  const start = performance.now();
  const child = spawn(process.execPath, ['--import', 'tsx/esm', 'src/scripts/snapshot.ts', 'scheduled'], { cwd: serverDir, stdio: ['ignore', 'ignore', 'inherit'] });
  let exitCode;
  child.once('exit', code => { exitCode = code ?? 1; });
  child.once('error', () => { exitCode = 1; });
  const during = [];
  while (exitCode === undefined) {
    during.push(insertOne());
    await yieldToEvents();
  }
  if (exitCode !== 0) throw new Error('The snapshot child process failed');

  console.log(JSON.stringify({
    machine: { platform: `${os.type()} ${os.release()} ${os.arch()}`, cpu: os.cpus()[0]?.model ?? 'unknown', cores: os.cpus().length, memoryBytes: os.totalmem(), node: process.version, sqlite: raw.prepare('SELECT sqlite_version()').pluck().get() },
    directory: target.dir,
    pragmas: Object.fromEntries(['journal_mode', 'synchronous', 'busy_timeout', 'wal_autocheckpoint', 'cache_size'].map(name => [name, raw.pragma(name, { simple: true })])),
    dataset: { seededMessages: options.messages, databaseBytes: size(target.env.DB_PATH) },
    insertOneCommit: summary(inserts),
    insertDuringSnapshot: summary(during),
    walPeakBytes,
    historyPage: summary(reads),
    snapshot: { inProcessMs: round(blocking), childProcessMs: round(performance.now() - start) },
    residentMemoryBytes: process.memoryUsage().rss,
  }, null, 2));
} catch (err) {
  failed = true;
  console.error(err);
} finally {
  target.database.closeDatabase();
  if (!options.out) fs.rmSync(target.dir, { recursive: true, force: true, maxRetries: 5 });
}
if (failed) process.exitCode = 1;
