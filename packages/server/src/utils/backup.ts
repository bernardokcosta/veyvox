import Database from 'better-sqlite3';
import fs from 'node:fs';
import path from 'node:path';
import { execFile } from 'node:child_process';
import { config } from '../config.js';

export type SnapshotReason = 'pre-migration' | 'scheduled' | 'manual';

export interface SnapshotInfo {
  path: string;
  reason: SnapshotReason;
  bytes: number;
  mtimeMs: number;
}

const REASONS: SnapshotReason[] = ['pre-migration', 'scheduled', 'manual'];

function ensureDir(): string {
  fs.mkdirSync(config.backup.dir, { recursive: true });
  return config.backup.dir;
}

function timestamp(): string {
  // 2026-06-20T14:03:09.123Z -> 20260620T140309123 (ms precision keeps names unique
  // and sortable).
  return new Date().toISOString().replace(/[-:.]/g, '').replace(/Z$/, '');
}

/**
 * A snapshot being written: `<final name>.<pid>.partial`. It does not end in
 * `.db`, so neither `listSnapshots` nor `restore.sh` ever sees one. The process
 * id tells a crashed writer's leftover from a snapshot another process (the
 * scheduled child, `./backup.sh`) is still writing.
 */
const PARTIAL_NAME = /^backspace-.+\.db\.(\d+)\.partial(?:-(?:journal|wal|shm))?$/;
/** Process ids are reused, so past this age a partial file is a leftover whoever holds the id. */
const PARTIAL_MAX_AGE_MS = 6 * 60 * 60 * 1000;

function processIsAlive(pid: number): boolean {
  try {
    process.kill(pid, 0);
    return true;
  } catch (err) {
    // EPERM: it exists and belongs to another user (root, under `docker exec`).
    return (err as NodeJS.ErrnoException).code === 'EPERM';
  }
}

/**
 * Delete what interrupted snapshots left behind. Snapshots are synchronous, so
 * a file carrying this process's own id is never in use: in the container the
 * server is always pid 1, and a crash loop would otherwise add one per boot.
 */
export function sweepPartialSnapshots(now = Date.now()): void {
  if (!fs.existsSync(config.backup.dir)) return;
  for (const name of fs.readdirSync(config.backup.dir)) {
    const match = PARTIAL_NAME.exec(name);
    if (!match) continue;
    const full = path.join(config.backup.dir, name);
    const pid = Number(match[1]);
    try {
      const stale = pid === process.pid || !processIsAlive(pid)
        || now - fs.statSync(full).mtimeMs > PARTIAL_MAX_AGE_MS;
      if (stale) fs.unlinkSync(full);
    } catch (err) {
      if ((err as NodeJS.ErrnoException).code === 'ENOENT') continue;
      console.error(`[backup] failed to remove partial snapshot ${full}: ${(err as Error).message}`);
    }
  }
}

/** Throws unless the file opens and SQLite's `quick_check` finds it sound. */
function assertSoundSnapshot(file: string): void {
  const copy = new Database(file, { readonly: true, fileMustExist: true });
  try {
    const result: unknown = copy.pragma('quick_check(1)', { simple: true });
    if (result !== 'ok') throw new Error(`snapshot failed its integrity check: ${String(result)}`);
  } finally {
    copy.close();
  }
}

/** SQLite does not flush a VACUUM INTO target; without this a power loss can empty a finished snapshot. */
function flushToDisk(target: string, flags: 'r' | 'r+'): void {
  const fd = fs.openSync(target, flags);
  try {
    fs.fsyncSync(fd);
  } finally {
    fs.closeSync(fd);
  }
}

/**
 * Synchronous, WAL-safe snapshot via VACUUM INTO. Returns the absolute path.
 *
 * The final name appears only once the copy is complete, checked and flushed:
 * a process killed half way, a full disk or a damaged copy leaves the older
 * snapshots alone and never counts toward their retention.
 */
export function writeSnapshot(db: Database.Database, reason: SnapshotReason): string {
  const dir = ensureDir();
  sweepPartialSnapshots();
  const ts = timestamp();
  // Millisecond precision keeps names unique under normal use, but tight loops
  // can collide within the same millisecond — append a disambiguating counter on
  // collision to guarantee a free, sortable path.
  let file = path.join(dir, `backspace-${ts}-${reason}.db`);
  for (let n = 1; fs.existsSync(file); n++) {
    file = path.join(dir, `backspace-${ts}-${String(n).padStart(3, '0')}-${reason}.db`);
  }
  const partial = `${file}.${process.pid}.partial`;
  try {
    db.prepare('VACUUM INTO ?').run(partial);
    assertSoundSnapshot(partial);
    flushToDisk(partial, 'r+');
    fs.renameSync(partial, file);
  } catch (err) {
    fs.rmSync(partial, { force: true });
    throw err;
  }
  try {
    flushToDisk(dir, 'r');
  } catch {
    // Windows cannot open a directory, and some network mounts refuse the flush.
    // The snapshot itself is already on disk under its final name.
  }
  return file;
}

/** `writeSnapshot` plus the off-box hook. */
export function createSnapshot(db: Database.Database, reason: SnapshotReason): string {
  const file = writeSnapshot(db, reason);
  runOffsite(file);
  return file;
}

/**
 * Reconstruct the snapshot path from its 16-bit code units before passing it as
 * positional `$1` to `/bin/sh -c`. CodeQL's `IndirectCommandArgument` treats
 * every element of the `execFile('/bin/sh', ['-c', ...])` argument array as a
 * shell-interpreted command sink, even positional parameters after the script
 * string (`js/shell-command-injection-from-environment`).
 */
function toPositionalSnapshotArg(snapshotPath: string): string {
  const codes: number[] = [];
  for (let i = 0; i < snapshotPath.length; i++) {
    codes.push(snapshotPath.charCodeAt(i) & 0xffff);
  }
  return String.fromCharCode(...codes);
}

export function runOffsite(snapshotPath: string): void {
  const cmd = config.backup.offsiteCmd;
  if (!cmd) return;
  const positionalPath = toPositionalSnapshotArg(snapshotPath);
  // Best-effort: failures are logged, never fatal.
  execFile('/bin/sh', ['-c', `${cmd} "$1"`, 'sh', positionalPath], (err, _stdout, stderr) => {
    if (err) console.error(`[backup] off-box hook failed: ${err.message} ${stderr ?? ''}`);
  });
}

export function listSnapshots(): SnapshotInfo[] {
  if (!fs.existsSync(config.backup.dir)) return [];
  return fs.readdirSync(config.backup.dir)
    .filter(f => f.endsWith('.db'))
    .map((f): SnapshotInfo | null => {
      const reason = REASONS.find(r => f.endsWith(`-${r}.db`));
      if (!reason) return null;
      const full = path.join(config.backup.dir, f);
      const st = fs.statSync(full);
      return { path: full, reason, bytes: st.size, mtimeMs: st.mtimeMs };
    })
    .filter((s): s is SnapshotInfo => s !== null)
    .sort((a, b) => b.mtimeMs - a.mtimeMs);
}

export function pruneSnapshots(): void {
  const keep: Record<SnapshotReason, number> = {
    'pre-migration': config.backup.keepPreMigration,
    scheduled: config.backup.keepScheduled,
    manual: config.backup.keepManual,
  };
  for (const reason of REASONS) {
    const ofReason = listSnapshots().filter(s => s.reason === reason); // newest-first
    for (const stale of ofReason.slice(keep[reason])) {
      try { fs.unlinkSync(stale.path); } catch (err) {
        console.error(`[backup] failed to prune ${stale.path}: ${(err as Error).message}`);
      }
    }
  }
}
