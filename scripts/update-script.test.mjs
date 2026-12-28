// ./update.sh and ./backup.sh of an instance of this version. The way from 1.x has tests
// of its own, in from-1.x.test.mjs.

import assert from 'node:assert/strict';
import { describe, test } from 'node:test';

import { IMAGE, Instance } from './fixtures/instance.mjs';

/** An instance for which the registry has another image. */
function outdated(t, { version = '2.1.0', broken = false, env } = {}) {
  const it = Instance.current({ env });
  t.after(() => it.remove());
  it.change({
    images: { ...it.state.images, 'sha256:newer': { program: 'current', version, broken } },
    registry: { [IMAGE]: 'sha256:newer' },
  });
  return it;
}

describe('update.sh', { concurrency: true }, () => {
  test('copies the database, then runs the newest image', async (t) => {
    const it = outdated(t);

    const { status, output } = await it.run('update.sh', ['--yes']);

    assert.equal(status, 0, output);
    assert.match(output, /Updated from 2\.0\.0 to 2\.1\.0/);
    assert.equal(it.state.containers.veyvox.image, 'sha256:newer');
    assert.deepEqual(it.state.changes, ['backup', 'compose pull veyvox', 'compose up veyvox']);
    assert.deepEqual(it.backups(), ['veyvox-1-manual.db']);
  });

  test('keeps a newer build of the same version', async (t) => {
    const it = outdated(t, { version: '2.0.0', env: 'VEYVOX_INSTALL_CHANNEL=source\n' });

    const { status, output } = await it.run('update.sh', ['--yes', '--no-backup']);

    assert.equal(status, 0, output);
    assert.match(output, /newer build of version 2\.0\.0/);
    assert.deepEqual(it.state.changes, ['compose build veyvox', 'compose up veyvox']);
  });

  test('restarts nothing for the image that runs already', async (t) => {
    const it = Instance.current();
    t.after(() => it.remove());

    const { status, output } = await it.run('update.sh', ['--yes']);

    assert.equal(status, 0, output);
    assert.ok(!it.state.changes.includes('compose up veyvox'), output);
  });

  for (const failing of ['backup', 'compose pull']) {
    test(`changes nothing when the ${failing} fails`, async (t) => {
      const it = outdated(t);
      it.change({ failing: [failing] });

      const { status, output } = await it.run('update.sh', ['--yes']);

      assert.equal(status, 1, output);
      assert.equal(it.state.containers.veyvox.image, 'sha256:new', output);
      assert.ok(!it.state.changes.includes('compose up veyvox'), output);
    });
  }

  test('puts the previous image back when the new one is not well', async (t) => {
    const it = outdated(t, { broken: true });

    const { status, output } = await it.run('update.sh', ['--yes']);

    assert.equal(status, 1, output);
    assert.equal(it.state.containers.veyvox.image, 'sha256:new', output);
    assert.equal(it.state.containers.veyvox.health, 'healthy', output);
    assert.match(output, /Version 2\.0\.0 runs again/);
  });

  test('changes nothing without somebody to ask', async (t) => {
    const it = outdated(t);

    const { status, output } = await it.run('update.sh');

    assert.equal(status, 1, output);
    assert.match(output, /update\.sh --yes/);
    assert.deepEqual(it.state.changes, []);
  });

  test('says what is wrong when the server has another name in a Compose file', async (t) => {
    const it = outdated(t);
    it.write('docker-compose.yml', it.read('docker-compose.yml').replace('  veyvox:', '  backspace:'));

    const { status, output } = await it.run('update.sh', ['--yes']);

    assert.equal(status, 1, output);
    assert.match(output, /It was[\s\S]*'backspace' before/);
    assert.deepEqual(it.state.changes, []);
  });
});

test('backup.sh says so when the server does not run', async (t) => {
  const it = Instance.empty();
  t.after(() => it.remove());

  const { status, output } = await it.run('backup.sh');

  assert.equal(status, 1);
  assert.match(output, /not running/);
});
