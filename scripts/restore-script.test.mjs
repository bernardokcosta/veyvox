import assert from 'node:assert/strict';
import { describe, test } from 'node:test';

import { Instance } from './fixtures/instance.mjs';

function instance(t, copies) {
  const it = Instance.current();
  t.after(() => it.remove());
  for (const [name, text] of Object.entries(copies)) {
    it.write(`data/backups/${name}`, text);
  }
  return it;
}

const saved = (it, kind) => it.backups().find((name) => new RegExp(`^${kind}-\\d{8}T\\d{6}-pre-restore\\.db$`).test(name));

describe('restore.sh', { concurrency: true }, () => {
  test('puts a copy in place and keeps the database of now', async (t) => {
    const it = instance(t, { 'a.db': 'current\nearlier\n' });
    it.write('data/veyvox.db-wal', 'not in the file yet');
    it.write('data/veyvox.db-shm', 'index');

    const { status, output } = await it.run('restore.sh', ['a.db'], { input: 'y\n' });

    assert.equal(status, 0, output);
    assert.equal(it.read('data/veyvox.db'), 'current\nearlier\n');
    assert.equal(it.has('data/veyvox.db-wal'), false, 'a new database never meets the old -wal');
    assert.equal(it.has('data/veyvox.db-shm'), false);
    assert.equal(it.read(`data/backups/${saved(it, 'veyvox')}`), 'current\none\n');
    assert.equal(it.read(`data/backups/${saved(it, 'veyvox')}-wal`), 'not in the file yet');
    assert.equal(it.state.containers.veyvox.state, 'running');
  });

  test('takes the -wal of a copy with it', async (t) => {
    const it = instance(t, { 'a.db': 'current\nearlier\n', 'a.db-wal': 'more' });

    const { output } = await it.run('restore.sh', ['data/backups/a.db'], { input: 'y\n' });

    assert.equal(it.read('data/veyvox.db-wal'), 'more', output);
  });

  test('has the server convert a copy of 1.x again', async (t) => {
    const it = instance(t, { 'old.db': 'legacy\nfirst\n' });
    it.write('data/backspace.db', 'legacy\nlast of 1.x\n');

    const { status, output } = await it.run('restore.sh', ['old.db'], { input: 'y\n' });

    assert.equal(status, 0, output);
    assert.equal(it.read('data/veyvox.db'), 'current\nfirst\n');
    assert.equal(it.read(`data/backups/${saved(it, 'veyvox')}`), 'current\none\n');
    assert.equal(it.read(`data/backups/${saved(it, 'backspace')}`), 'legacy\nlast of 1.x\n');
  });

  test('refuses a damaged copy before it stops the server', async (t) => {
    const it = instance(t, { 'bad.db': 'damaged\n' });

    const { status, output } = await it.run('restore.sh', ['bad.db'], { input: 'y\n' });

    assert.equal(status, 1, output);
    assert.equal(it.state.containers.veyvox.state, 'running');
    assert.equal(it.read('data/veyvox.db'), 'current\none\n');
  });

  test('changes nothing without a yes', async (t) => {
    const it = instance(t, { 'a.db': 'current\nearlier\n' });

    const { status, output } = await it.run('restore.sh', ['a.db']);

    assert.equal(status, 0, output);
    assert.equal(it.read('data/veyvox.db'), 'current\none\n');
    assert.ok(!it.state.changes.includes('compose stop veyvox'));
  });

  test('says how to go on when it cannot put the copy in place', async (t) => {
    const it = instance(t, { 'a.db': 'current\nearlier\n' });
    // Nothing can be renamed over it.
    it.write('data/veyvox.db.restoring/x', '');

    const { status, output } = await it.run('restore.sh', ['a.db'], { input: 'y\n' });

    assert.equal(status, 1, output);
    assert.match(output, new RegExp(`To go back[^\\n]*${saved(it, 'veyvox')}`));
  });

  test('leaves the database alone when there is no room for the copy', async (t) => {
    const it = instance(t, { 'a.db': 'current\nearlier\n' });
    it.program('cp', '#!/usr/bin/env bash\necho "No space left on device" >&2\nexit 1\n');

    const { status, output } = await it.run('restore.sh', ['a.db'], { input: 'y\n' });

    assert.equal(status, 1, output);
    assert.equal(it.read('data/veyvox.db'), 'current\none\n');
    assert.match(output, /brings it back/);
  });

  test('lists the copies there are', async (t) => {
    const it = instance(t, { 'a.db': 'current\n', 'b.db': 'legacy\n' });

    const { status, output } = await it.run('restore.sh');

    assert.equal(status, 0);
    assert.match(output, /a\.db/);
    assert.match(output, /b\.db/);
  });

  test('waits until an instance of 1.x was moved', async (t) => {
    const it = Instance.of1x();
    t.after(() => it.remove());
    const files = Instance.empty();
    t.after(() => files.remove());
    for (const name of ['restore.sh', 'scripts/ops/common.sh', 'scripts/ops/from-1.x.sh']) {
      it.write(name, files.read(name));
    }
    it.write('data/backups/a.db', 'legacy\n');

    const { status, output } = await it.run('restore.sh', ['a.db'], { input: 'y\n' });

    assert.equal(status, 1);
    assert.match(output, /Finish \.\/update\.sh first/);
  });
});
