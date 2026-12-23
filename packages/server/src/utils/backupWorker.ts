import { execFile, type ChildProcess } from 'node:child_process';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { config } from '../config.js';
import { pruneSnapshots, runOffsite } from './backup.js';
import { recordScheduledBackup } from './metrics.js';

/** A child that takes longer than this is stuck (a dead network mount), and must not block every later snapshot. */
const SNAPSHOT_TIMEOUT_MS = 6 * 60 * 60 * 1000;

// `.ts` from source (what every deployment runs), `.js` from a compiled tree.
const here = fileURLToPath(import.meta.url);
const snapshotScript = path.resolve(path.dirname(here), `../scripts/snapshot${path.extname(here)}`);

let timer: ReturnType<typeof setInterval> | null = null;
let running: ChildProcess | null = null;

/**
 * Take the snapshot in a child process. `VACUUM INTO` is synchronous and reads
 * the whole database, so in this process it would freeze chat and voice
 * signalling for as long as the copy takes. SQLite lets the child read a
 * consistent state while the server keeps writing.
 */
function runScheduledSnapshot(): void {
  if (running) {
    console.error('[backup] scheduled snapshot skipped: the previous one is still running');
    return;
  }
  const startedAt = performance.now();
  // execArgv carries `--import tsx/esm`; the working directory it resolves from is inherited.
  const child = execFile(
    process.execPath,
    [...process.execArgv, snapshotScript, 'scheduled'],
    { timeout: SNAPSHOT_TIMEOUT_MS, windowsHide: true },
    (err, stdout, stderr) => {
      // Stopped with the server: nobody is waiting for this one.
      if (running !== child) return;
      running = null;
      const snapshot = /^Scheduled snapshot written: (.+?)\r?$/m.exec(stdout)?.[1];
      const seconds = (performance.now() - startedAt) / 1000;
      if (err || !snapshot) {
        recordScheduledBackup(false, seconds);
        console.error(`[backup] scheduled snapshot failed: ${stderr.trim() || err?.message || 'no snapshot was reported'}`);
        return;
      }
      recordScheduledBackup(true, seconds);
      pruneSnapshots();
      // From here, not from the child: an upload that hangs must not count as a running snapshot.
      runOffsite(snapshot);
      console.log(`[backup] scheduled snapshot written: ${snapshot}`);
    },
  );
  running = child;
}

export function startBackupWorker(): void {
  if (config.backup.disabled) {
    console.log('[backup] scheduled worker disabled via BACKUP_DISABLED');
    return;
  }
  if (timer) return;
  timer = setInterval(runScheduledSnapshot, config.backup.intervalHours * 60 * 60 * 1000);
  // Do not keep the event loop alive solely for backups.
  if (typeof timer.unref === 'function') timer.unref();
  console.log(`[backup] scheduled worker started (every ${config.backup.intervalHours}h)`);
}

export function stopBackupWorker(): void {
  if (timer) {
    clearInterval(timer);
    timer = null;
  }
  // An open reader would keep the shutdown checkpoint from folding the WAL
  // into the database file. The partial file it leaves is swept later.
  const child = running;
  running = null;
  child?.kill();
}
