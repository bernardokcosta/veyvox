import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import Database from 'better-sqlite3';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { bash, prepareInstall, runRestore } from './helpers/restoreScript.js';

const SNAPSHOT = 'backspace-20260101T000000000-manual.db';
let root: string, dataDir: string, backupDir: string;

function rows(file: string): string[] {
  const db = new Database(file, { fileMustExist: true });
  try {
    expect(db.pragma('integrity_check', { simple: true })).toBe('ok');
    return (db.prepare('SELECT v FROM t ORDER BY v').all() as Array<{ v: string }>).map(row => row.v);
  } finally { db.close(); }
}

/** A live database as a killed server leaves it: the last commit is only in the -wal. */
function writeKilledDatabase(): void {
  const source = path.join(root, 'source.db');
  const db = new Database(source);
  db.pragma('journal_mode = WAL');
  db.exec('CREATE TABLE t (v TEXT)');
  db.prepare('INSERT INTO t VALUES (?)').run('checkpointed');
  db.pragma('wal_checkpoint(TRUNCATE)');
  db.prepare('INSERT INTO t VALUES (?)').run('only in wal');
  fs.copyFileSync(source, path.join(dataDir, 'backspace.db'));
  fs.copyFileSync(`${source}-wal`, path.join(dataDir, 'backspace.db-wal'));
  db.close();
}

beforeEach(() => {
  root = fs.mkdtempSync(path.join(os.tmpdir(), 'veyvox-restore-'));
  ({ dataDir, backupDir } = prepareInstall(root));
  writeKilledDatabase();
  const snapshot = new Database(path.join(backupDir, SNAPSHOT));
  snapshot.exec("CREATE TABLE t (v TEXT); INSERT INTO t VALUES ('from snapshot')");
  snapshot.close();
});
afterEach(() => { fs.rmSync(root, { recursive: true, force: true }); });

const preRestoreCopies = (): string[] => fs.readdirSync(backupDir).filter(name => name.endsWith('-pre-restore.db'));

describe.skipIf(!bash)('restore.sh', () => {
  it('installs the snapshot, keeps commits that were only in the WAL, and can be undone', () => {
    const restored = runRestore(root, SNAPSHOT);
    expect(restored.status, restored.output).toBe(0);
    expect(restored.dockerCalls).toEqual(['compose run', 'compose stop', 'run --rm', 'compose start']);
    expect(rows(path.join(dataDir, 'backspace.db'))).toEqual(['from snapshot']);

    const [copy] = preRestoreCopies();
    expect(copy).toBeDefined();
    const undone = runRestore(root, copy!);
    expect(undone.status, undone.output).toBe(0);
    expect(rows(path.join(dataDir, 'backspace.db'))).toEqual(['checkpointed', 'only in wal']);
    expect(fs.readdirSync(dataDir).filter(name => name.includes('restoring'))).toEqual([]);
  }, 60_000);

  it('refuses a damaged snapshot before the server is stopped', () => {
    const file = path.join(backupDir, SNAPSHOT);
    fs.truncateSync(file, fs.statSync(file).size / 2);
    const result = runRestore(root, SNAPSHOT);
    expect(result.status).toBe(1);
    expect(result.output).toContain('This snapshot is damaged');
    expect(result.dockerCalls).toEqual(['compose run']);
    expect(rows(path.join(dataDir, 'backspace.db'))).toEqual(['checkpointed', 'only in wal']);
  }, 60_000);

  it('leaves the live database and its WAL alone when a copy fails', () => {
    // As a full disk would: the copy of the live database into backups/ fails.
    const result = runRestore(root, SNAPSHOT, {
      beforeSwap: 'cp() { case "$2" in backups/*) echo "No space left on device" >&2; return 1 ;; *) command cp "$@" ;; esac; };',
    });
    expect(result.status).toBe(1);
    expect(result.output).toContain('was not changed');
    expect(result.dockerCalls).not.toContain('compose start');
    expect(preRestoreCopies()).toEqual([]);
    expect(fs.readdirSync(dataDir).sort()).toEqual(['backspace.db', 'backspace.db-wal', 'backups']);
    expect(rows(path.join(dataDir, 'backspace.db'))).toEqual(['checkpointed', 'only in wal']);
  }, 60_000);
});
