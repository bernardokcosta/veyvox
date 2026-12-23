import os from 'node:os';
import Database from 'better-sqlite3';
import { config } from '../config.js';
import { createSnapshot, pruneSnapshots, writeSnapshot } from '../utils/backup.js';

// Standalone snapshot CLI, a FRESH node process: getRawDb() would be undefined
// here, so it opens its own handle. VACUUM INTO takes a consistent read snapshot,
// so this is safe to run concurrently with the live server on the same WAL database.
//
//   (no argument)  manual snapshot, run via `./backup.sh` → docker exec.
//   scheduled      run by utils/backupWorker.ts, which reads the path below and
//                  does the pruning and the off-box hook itself.
const scheduled = process.argv[2] === 'scheduled';
if (scheduled) {
  try {
    // The copy can wait; the server answering people next to it cannot.
    os.setPriority(os.constants.priority.PRIORITY_BELOW_NORMAL);
  } catch {
    // Not permitted on this host. The snapshot is only less polite.
  }
}

const db = new Database(config.dbPath, { fileMustExist: true });
try {
  if (scheduled) {
    console.log('Scheduled snapshot written: ' + writeSnapshot(db, 'scheduled'));
  } else {
    const p = createSnapshot(db, 'manual');
    pruneSnapshots();
    console.log('Manual snapshot written: ' + p);
  }
} finally {
  db.close();
}
