import { afterAll, beforeAll, describe, expect, it } from 'vitest';
import { spawnSync } from 'node:child_process';
import { once } from 'node:events';
import crypto from 'node:crypto';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import Database from 'better-sqlite3';
import { spawnInstance, stopInstance, type SpawnedInstance, type SpawnInstanceOptions } from './helpers/instanceHarness.js';
import { registerLocal, type TestUser } from './helpers/testUsers.js';
import { bash, prepareInstall, runRestore } from './helpers/restoreScript.js';

/**
 * One instance through the two disasters a self-hoster actually meets: the
 * process dies without warning, and the database has to go back to a snapshot.
 */
const serverDir = path.resolve(import.meta.dirname, '..');
let root: string, dataDir: string, backupDir: string;
let options: SpawnInstanceOptions;
let instance: SpawnedInstance | undefined;
let user: TestUser, channelId: string, snapshotName: string;
const beforeSnapshot = Array.from({ length: 5 }, (_, index) => `before ${index}`);
const afterSnapshot = Array.from({ length: 20 }, (_, index) => `after ${index}`);

async function call<T>(method: string, route: string, body?: unknown): Promise<T> {
  const response = await fetch(`${instance!.origin}/api${route}`, {
    method,
    headers: { authorization: `Bearer ${user.token}`, ...(body === undefined ? {} : { 'content-type': 'application/json' }) },
    ...(body === undefined ? {} : { body: JSON.stringify(body) }),
  });
  const result: unknown = await response.json();
  expect(response.status, JSON.stringify(result)).toBeLessThan(300);
  return result as T;
}
const send = (content: string): Promise<unknown> => call('POST', `/channels/${channelId}/messages`, { content });
async function history(): Promise<string[]> {
  const page = await call<Array<{ content: string; type?: string }>>('GET', `/channels/${channelId}/messages?limit=100`);
  return page.map(message => message.content).filter(content => /^(before|after) \d+$/.test(content)).sort();
}

beforeAll(async () => {
  root = fs.mkdtempSync(path.join(os.tmpdir(), 'veyvox-recovery-'));
  ({ dataDir, backupDir } = prepareInstall(root));
  fs.mkdirSync(path.join(dataDir, 'uploads'));
  options = {
    domain: 'native.test.local', dbPath: path.join(dataDir, 'backspace.db'), storagePath: path.join(dataDir, 'uploads'),
    jwtSecret: crypto.randomBytes(32).toString('hex'), logPath: path.join(root, 'server.log'),
  };
  instance = await spawnInstance(options);
  user = await registerLocal(instance, 'recovery');
  const space = await call<{ id: string }>('POST', '/spaces', { name: 'Recovery' });
  const channel = await call<{ id: string }>('POST', `/spaces/${space.id}/channels`, { name: 'recovery', type: 'text' });
  channelId = channel.id;
}, 90_000);

afterAll(async () => {
  if (instance) await stopInstance(instance);
  fs.rmSync(root, { recursive: true, force: true, maxRetries: 5 });
});

describe('crash and restore', () => {
  it('keeps every acknowledged message exactly once after a SIGKILL', async () => {
    for (const content of beforeSnapshot) await send(content);

    // What the scheduled worker runs, next to the live server.
    const snapshot = spawnSync(process.execPath, ['--import', 'tsx/esm', 'src/scripts/snapshot.ts', 'scheduled'], {
      cwd: serverDir, encoding: 'utf8',
      env: { ...process.env, NODE_ENV: 'test', JWT_SECRET: options.jwtSecret, DB_PATH: options.dbPath, BACKUP_DIR: backupDir },
    });
    expect(snapshot.status, snapshot.stderr).toBe(0);
    const written = /^Scheduled snapshot written: (.+?)\r?$/m.exec(snapshot.stdout)?.[1];
    expect(written && path.dirname(written)).toBe(backupDir);
    snapshotName = path.basename(written!);
    expect(fs.readdirSync(backupDir)).toEqual([snapshotName]);

    for (const content of afterSnapshot) await send(content);
    const exited = once(instance!.proc, 'exit');
    instance!.proc.kill('SIGKILL');
    await exited;

    instance = await spawnInstance(options);
    expect(await history()).toEqual([...beforeSnapshot, ...afterSnapshot].sort());
    await send('after 20');
    const db = new Database(options.dbPath, { readonly: true });
    try { expect(db.pragma('integrity_check', { simple: true })).toBe('ok'); } finally { db.close(); }
  }, 120_000);

  it.skipIf(!bash)('boots on a restored snapshot with the old messages, and keeps the replaced ones', async () => {
    const exited = once(instance!.proc, 'exit');
    instance!.proc.kill('SIGKILL');
    await exited;

    const restored = runRestore(root, snapshotName);
    expect(restored.status, restored.output).toBe(0);
    instance = await spawnInstance(options);
    expect(await history()).toEqual(beforeSnapshot);
    await send('after 0');

    const copy = fs.readdirSync(backupDir).find(name => name.endsWith('-pre-restore.db'))!;
    const db = new Database(path.join(backupDir, copy));
    try {
      expect(db.pragma('integrity_check', { simple: true })).toBe('ok');
      expect(db.prepare("SELECT COUNT(*) AS n FROM messages WHERE content LIKE 'after %'").get()).toEqual({ n: 21 });
    } finally { db.close(); }
  }, 120_000);
});
