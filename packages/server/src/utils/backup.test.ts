import { describe, it, expect, beforeEach, afterEach, vi } from 'vitest';
import Database from 'better-sqlite3';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { spawnSync } from 'node:child_process';

let tmpDir: string;

vi.mock('../config.js', () => ({
  config: {
    backup: {
      get dir() { return tmpDir; },
      intervalHours: 24, keepScheduled: 2, keepPreMigration: 2, keepManual: 2,
      offsiteCmd: undefined, disabled: false,
    },
  },
}));

import { createSnapshot, pruneSnapshots, listSnapshots } from './backup.js';

function seededDb(): Database.Database {
  const db = new Database(':memory:');
  db.exec('CREATE TABLE t (id INTEGER PRIMARY KEY, v TEXT)');
  db.prepare('INSERT INTO t (v) VALUES (?)').run('a');
  db.prepare('INSERT INTO t (v) VALUES (?)').run('b');
  return db;
}

beforeEach(() => { tmpDir = fs.mkdtempSync(path.join(os.tmpdir(), 'bk-')); });
afterEach(() => { fs.rmSync(tmpDir, { recursive: true, force: true }); });

describe('createSnapshot', () => {
  it('writes a valid standalone DB with identical rows', () => {
    const db = seededDb();
    const out = createSnapshot(db, 'manual');
    expect(fs.existsSync(out)).toBe(true);
    const copy = new Database(out, { readonly: true });
    const n = (copy.prepare('SELECT COUNT(*) AS n FROM t').get() as { n: number }).n;
    expect(n).toBe(2);
    copy.close();
  });

  it('encodes the reason in the filename', () => {
    const db = seededDb();
    const out = createSnapshot(db, 'pre-migration');
    expect(path.basename(out)).toMatch(/pre-migration\.db$/);
  });
});

describe('pruneSnapshots', () => {
  it('keeps only keep<Reason> newest per reason', () => {
    const db = seededDb();
    for (let i = 0; i < 4; i++) {
      // unique names: createSnapshot uses a timestamp; force distinct mtimes
      const p = createSnapshot(db, 'manual');
      fs.utimesSync(p, new Date(1000 + i), new Date(1000 + i));
    }
    pruneSnapshots();
    const remaining = listSnapshots().filter(s => s.reason === 'manual');
    expect(remaining.length).toBe(2); // keepManual = 2
  });
});

/** A connection whose VACUUM INTO writes `bytes` (then throws, if asked to) instead of a full copy. */
function interruptedDb(bytes: Buffer, error?: Error): Database.Database {
  return {
    prepare: () => ({ run: (target: string) => { fs.writeFileSync(target, bytes); if (error) throw error; } }),
  } as unknown as Database.Database;
}

describe('unfinished snapshots', () => {
  it('rejects a damaged copy and keeps the older snapshots', () => {
    const db = seededDb();
    db.exec("INSERT INTO t (v) SELECT hex(randomblob(2000)) FROM (SELECT 1 UNION SELECT 2 UNION SELECT 3 UNION SELECT 4)");
    const good = createSnapshot(db, 'scheduled');
    const bytes = fs.readFileSync(good);

    expect(() => createSnapshot(interruptedDb(bytes.subarray(0, bytes.length / 2)), 'scheduled')).toThrow();
    expect(() => createSnapshot(interruptedDb(bytes.subarray(0, 100), new Error('database or disk is full')), 'scheduled')).toThrow('disk is full');
    pruneSnapshots();
    expect(fs.readdirSync(tmpDir)).toEqual([path.basename(good)]);
  });

  it('never lists a partial file, and sweeps it once its writer is gone', () => {
    const exited = spawnSync(process.execPath, ['-e', '']).pid;
    const crashed = `backspace-20260101T000000000-scheduled.db.${exited}.partial`;
    const own = `backspace-20260101T000000001-pre-migration.db.${process.pid}.partial`;
    const inUse = `backspace-20260101T000000002-manual.db.${process.ppid}.partial`;
    const abandoned = `backspace-20260101T000000003-manual.db.${process.ppid}.partial`;
    for (const name of [crashed, own, inUse, abandoned]) fs.writeFileSync(path.join(tmpDir, name), 'x');
    fs.utimesSync(path.join(tmpDir, abandoned), new Date(1000), new Date(1000));
    expect(listSnapshots()).toEqual([]);

    const written = createSnapshot(seededDb(), 'manual');
    expect(fs.readdirSync(tmpDir).sort()).toEqual([inUse, path.basename(written)].sort());
  });

  it('still lists and prunes snapshots written by earlier versions', () => {
    for (const day of ['01', '02', '03']) {
      const file = path.join(tmpDir, `backspace-202601${day}T000000000-manual.db`);
      fs.writeFileSync(file, 'x');
      fs.utimesSync(file, new Date(Number(day) * 1000), new Date(Number(day) * 1000));
    }
    pruneSnapshots();
    expect(listSnapshots().map(s => path.basename(s.path))).toEqual([
      'backspace-20260103T000000000-manual.db', 'backspace-20260102T000000000-manual.db',
    ]);
  });
});
