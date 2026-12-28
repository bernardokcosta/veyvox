// The way of an instance of 1.18.x to this version: the real update.sh of 1.18.7, real
// git and the real scripts, with a Docker that is only played.

import assert from 'node:assert/strict';
import { describe, test } from 'node:test';

import { Instance, OLD_ENV, OLD_IMAGE } from './fixtures/instance.mjs';

function instance(t, options) {
  const it = Instance.of1x(options);
  t.after(() => it.remove());
  return it;
}

/** Nothing of the old instance is missing, and the new server has all of it. */
function assertMoved(it, messages = ['one'], output = '') {
  const { containers } = it.state;
  assert.deepEqual(Object.keys(containers).sort(), ['caddy', 'veyvox'], output);
  assert.equal(containers.veyvox.health, 'healthy', output);
  assert.equal(it.read('data/veyvox.db'), `${['current', ...messages].join('\n')}\n`, output);
  assert.equal(it.read('data/backspace.db'), `${['legacy', ...messages].join('\n')}\n`, output);
  assert.equal(it.read('.env.1.x'), OLD_ENV, output);
  assert.doesNotMatch(it.read('.env'), /BACKSPACE_|LIVEKIT/, output);
}

/** The old server runs with its own database, as if nobody had tried. */
function assertOldServerRuns(it, output) {
  const { containers } = it.state;
  assert.equal(containers.backspace?.state, 'running', output);
  assert.equal(containers.livekit?.state, 'running', output);
  assert.equal(containers.veyvox, undefined, output);
  assert.equal(it.read('data/backspace.db'), 'legacy\none\n', output);
}

describe('from 1.x', { concurrency: true }, () => {
  test('the update.sh of 1.18.7 brings the instance to this version', async (t) => {
    const it = instance(t);

    const { output } = await it.run('update.sh', ['--yes']);

    assertMoved(it, ['one'], output);
    assert.deepEqual(it.backups(), ['backspace-1-manual.db']);
    assert.match(output, /The new version of update\.sh goes on from here/);
    assert.match(output, /50000\/UDP and 50000\/TCP/);
    assert.match(output, /7778\/UDP +optional/);
    assert.equal(it.state.tags[OLD_IMAGE], 'sha256:old', 'the old image stays for going back');
  });

  test('a pre-release is only for who asks for it', async (t) => {
    const it = instance(t);
    const beta = 'ghcr.io/bernardokcosta/veyvox:1.19.0-beta-1';
    it.change({ registry: { [OLD_IMAGE]: 'sha256:old', [beta]: 'sha256:new' } });
    it.checkOutAs('v1.19.0-beta-1');
    it.write('.env', `${it.read('.env')}VEYVOX_IMAGE_TAG=1.19.0-beta-1\n`);

    const { status, output } = await it.run('update.sh', ['--yes']);

    assert.equal(status, 0, output);
    assert.equal(it.state.containers.veyvox?.health, 'healthy', output);
    assert.equal(it.state.tags[beta], 'sha256:new', output);
    assert.match(it.read('.env'), /^VEYVOX_IMAGE_TAG=1\.19\.0-beta-1$/m);
  });

  test('without a backup the old update.sh stops and the new one finishes', async (t) => {
    const it = instance(t);

    const first = await it.run('update.sh', ['--yes', '--no-backup']);

    assert.equal(first.status, 1, first.output);
    assertOldServerRuns(it, first.output);

    const second = await it.run('update.sh', ['--yes']);

    assert.equal(second.status, 0, second.output);
    assertMoved(it, ['one'], second.output);
  });

  test('.env keeps every setting under its new name', async (t) => {
    const it = instance(t);

    await it.run('update.sh', ['--yes']);

    assert.equal(it.read('.env'), `# Veyvox Configuration
DOMAIN=chat.example.com
DEPLOY_MODE=allinone
PORT=3000
HOST=0.0.0.0
JWT_SECRET=0123456789abcdef0123456789abcdef
REGISTRATION_OPEN=false

COMPOSE_PROFILES=extra

VEYVOX_SOURCE_URL=https://example.com/fork?a=1&b=$HOME
VEYVOX_INSTALL_CHANNEL=prebuilt
`);
  });

  test('a database that cannot be converted stops nothing', async (t) => {
    const it = instance(t, { database: ['too old'] });

    const { output } = await it.run('update.sh', ['--yes']);

    assert.equal(it.state.containers.backspace.state, 'running', output);
    assert.ok(!it.state.changes.some((change) => change.startsWith('stop')), output);
    assert.match(output, /git checkout v1\.18\.7/);
  });

  test('an instance that is kept on a version of 1.x stays there', async (t) => {
    const it = instance(t, { env: `${OLD_ENV}BACKSPACE_IMAGE_TAG=1.18.7\n` });

    const { output } = await it.run('update.sh', ['--yes']);

    assertOldServerRuns(it, output);
    assert.match(output, /BACKSPACE_IMAGE_TAG=1\.18\.7/);
    assert.equal(it.has('.env.1.x'), false);
  });

  test('a second copy of the directory does not touch the server of the first', async (t) => {
    const it = instance(t);
    const { containers } = it.state;
    containers.backspace.data = it.base;
    it.change({ containers });

    const { output } = await it.run('update.sh', ['--yes']);

    assertOldServerRuns(it, output);
    assert.match(output, /in the directory it was installed in/);
  });

  test('changes of the owner in the way of the new files leave 1.x as it is', async (t) => {
    const it = instance(t);
    it.write('docker-compose.yml', `${it.read('docker-compose.yml')}# mine\n`);

    const { output } = await it.run('update.sh', ['--yes', '--no-backup']);

    assertOldServerRuns(it, output);
    assert.match(output, /Already running the newest image/);
  });

  for (const failing of ['backup of 1.x', 'compose pull', 'run check', 'stop backspace', 'compose up']) {
    test(`after a failure of "${failing}" the old server runs, and the next try works`, async (t) => {
      const it = instance(t);
      it.change({ failing: [failing] });

      const first = await it.run('update.sh', ['--yes']);

      assert.notEqual(first.status, 0, first.output);
      assertOldServerRuns(it, first.output);

      it.change({ failing: [] });
      const second = await it.run('update.sh', ['--yes']);

      assertMoved(it, ['one'], second.output);
    });
  }

  test('a new server that is not well makes room for the old one, which loses nothing', async (t) => {
    const it = instance(t);
    const { images } = it.state;
    it.change({ images: { ...images, 'sha256:new': { ...images['sha256:new'], broken: true } } });

    const first = await it.run('update.sh', ['--yes']);

    assertOldServerRuns(it, first.output);
    assert.equal(it.has('data/veyvox.db'), false, first.output);
    assert.ok(it.backups().some((name) => /^veyvox-.*-pre-restore\.db$/.test(name)), first.output);

    // People go on writing, and the next version works.
    it.write('data/backspace.db', 'legacy\none\ntwo\n');
    it.change({ images });
    const second = await it.run('update.sh', ['--yes']);

    assertMoved(it, ['one', 'two'], second.output);
  });

  test('a new server that was started by hand next to the old one is replaced', async (t) => {
    const it = instance(t);
    const { containers } = it.state;
    it.write('data/veyvox.db', 'current\nstale\n');
    containers.veyvox = { image: 'sha256:new', project: 'instance', state: 'restarting', health: 'starting', restarts: 0 };
    it.change({ containers });

    const { output } = await it.run('update.sh', ['--yes']);

    assertMoved(it, ['one'], output);
  });

  test('two servers that both work are left for somebody to decide', async (t) => {
    const it = instance(t);
    const { containers } = it.state;
    containers.veyvox = { ...containers.backspace, image: 'sha256:new' };
    it.change({ containers });

    const { output } = await it.run('update.sh', ['--yes']);

    assert.equal(it.state.containers.backspace.state, 'running', output);
    assert.equal(it.state.containers.veyvox.state, 'running', output);
    assert.match(output, /each with a database of its own/);
  });

  test('a LiveKit of somebody else is left alone', async (t) => {
    const it = instance(t);
    const { containers } = it.state;
    containers.livekit.project = 'another';
    it.change({ containers });

    const { output } = await it.run('update.sh', ['--yes']);

    assert.equal(it.state.containers.livekit?.state, 'running', output);
    assert.equal(it.state.containers.backspace, undefined, output);
  });

  test('wherever the power goes out, running it again finishes it', async (t) => {
    const whole = instance(t);
    await whole.run('update.sh', ['--yes']);
    const { changes } = whole.state;
    assert.ok(changes.length >= 8, changes.join('\n'));

    await Promise.all(changes.map(async (last, index) => {
      const it = instance(t);
      it.change({ powerOutAfter: index + 1 });

      const first = await it.run('update.sh', ['--yes']);

      assert.equal(it.read('data/backspace.db'), 'legacy\none\n', `after ${last}: ${first.output}`);

      it.change({ powerOutAfter: 0 });
      const second = await it.run('update.sh', ['--yes']);

      assertMoved(it, ['one'], `after ${last}: ${first.output}\n=== again\n${second.output}`);
    }));
  });
});
