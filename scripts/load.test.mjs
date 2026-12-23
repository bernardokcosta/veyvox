import { test } from 'node:test';
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';

// The load tools import the server's sources, so a change there can break them
// unnoticed until somebody needs a measurement. Tiny runs, no thresholds.
const run = (script, ...args) => spawnSync(process.execPath, [path.join(import.meta.dirname, 'load', script), ...args], { encoding: 'utf8' });

test('seed writes a new directory only, never an existing one', t => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), 'veyvox-seed-test-'));
  t.after(() => fs.rmSync(root, { recursive: true, force: true }));
  const out = path.join(root, 'instance');
  const seeded = run('seed.mjs', '--out', out, '--users', '3', '--channels', '2', '--messages', '10');
  assert.equal(seeded.status, 0, seeded.stderr);
  const seed = JSON.parse(fs.readFileSync(path.join(out, 'seed.json'), 'utf8'));
  assert.equal(seed.users.length, 3);
  assert.equal(seed.channelIds.length, 2);
  assert.match(fs.readFileSync(path.join(out, 'server.env'), 'utf8'), /^HOST='127\.0\.0\.1'$/m);

  const before = fs.readFileSync(path.join(out, 'seed.json'), 'utf8');
  const refused = run('seed.mjs', '--out', out);
  assert.notEqual(refused.status, 0);
  assert.match(refused.stderr, /already exists/);
  assert.equal(fs.readFileSync(path.join(out, 'seed.json'), 'utf8'), before);
});

test('the SQLite benchmark reports every measurement', () => {
  const bench = run('sqlite-bench.mjs', '--messages', '200', '--inserts', '20', '--reads', '5');
  assert.equal(bench.status, 0, bench.stderr);
  const report = JSON.parse(bench.stdout.slice(bench.stdout.indexOf('\n{') + 1));
  assert.equal(report.pragmas.journal_mode, 'wal');
  assert.equal(report.insertOneCommit.count, 20);
  assert.equal(report.historyPage.count, 5);
  assert.ok(report.snapshot.inProcessMs > 0 && report.snapshot.childProcessMs > 0);
  assert.equal(fs.existsSync(report.directory), false);
});
