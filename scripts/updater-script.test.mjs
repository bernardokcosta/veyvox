// scripts/ops/updater.sh, which starts ./update.sh for the administration of Veyvox, and how
// ./update.sh goes from one version that is not finished to the next.

import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { describe, test } from 'node:test';

import { IMAGE, Instance } from './fixtures/instance.mjs';

const UPDATER = 'scripts/ops/updater.sh';
const REQUEST = 'data/update-request';

/** Lets there be a systemd, which only notes what it is told. */
function withSystemd(it) {
  for (const name of ['systemd', 'units']) fs.mkdirSync(path.join(it.base, name));
  it.program('systemctl', `#!/usr/bin/env bash\necho "$*" >> "${path.join(it.base, 'systemctl.log').replaceAll('\\', '/')}"\n`);
  return {
    unit: (kind) => fs.readFileSync(path.join(it.base, 'units', `veyvox-updater.${kind}`), 'utf8'),
    units: () => fs.readdirSync(path.join(it.base, 'units')),
    told: () => fs.readFileSync(path.join(it.base, 'systemctl.log'), 'utf8').trim().split('\n'),
  };
}

const said = (it) => {
  const { state, reason, at } = JSON.parse(it.read('updater/status.json'));
  assert.ok(Math.abs(Date.now() - at) < 600_000);
  return [state, reason];
};

/** An instance for which there is a newer image. */
function outdated(t, { env, broken = false } = {}) {
  const it = Instance.current({ env });
  t.after(() => it.remove());
  it.change({
    images: { ...it.state.images, 'sha256:newer': { program: 'current', version: '2.1.0', broken } },
    registry: { [IMAGE]: 'sha256:newer' },
  });
  return it;
}

describe('the updater', { concurrency: true }, () => {
  test('waits for requests once an update was made by hand', async (t) => {
    const it = outdated(t);
    const systemd = withSystemd(it);

    const { status, output } = await it.run('update.sh', ['--yes']);

    assert.equal(status, 0, output);
    assert.match(systemd.unit('path'), /^PathExists=.*\/instance\/data\/update-request$/m);
    assert.match(systemd.unit('service'), /^ExecStart=.*updater\.sh run$/m);
    assert.deepEqual(systemd.told(), ['daemon-reload', 'enable --quiet veyvox-updater.path', 'restart veyvox-updater.path']);
    assert.deepEqual(said(it), ['ready', null]);

    await it.run(UPDATER, ['install']);
    assert.equal(systemd.told().length, 3, 'nothing is done twice');
  });

  test('is not there without systemd', async (t) => {
    const it = outdated(t);

    const { status, output } = await it.run('update.sh', ['--yes']);

    assert.equal(status, 0, output);
    assert.ok(!it.has('updater/status.json'), output);
  });

  test('goes away where the operator does not want it', async (t) => {
    const it = outdated(t);
    const systemd = withSystemd(it);
    await it.run(UPDATER, ['install']);
    it.write('.env', `${it.read('.env')}VEYVOX_UPDATER=false\n`);

    const { status, output } = await it.run('update.sh', ['--yes']);

    assert.equal(status, 0, output);
    assert.deepEqual(systemd.units(), []);
    assert.ok(!it.has('updater/status.json'));
  });

  test('updates and says that it is done', async (t) => {
    const it = outdated(t);
    it.write(REQUEST, '');

    const { status, output } = await it.run(UPDATER, ['run']);

    assert.equal(status, 0, output);
    assert.equal(it.state.containers.veyvox.image, 'sha256:newer', output);
    assert.deepEqual(it.backups(), ['veyvox-1-manual.db']);
    assert.ok(!it.has(REQUEST), 'or systemd would start it again');
    assert.deepEqual(said(it), ['done', null]);
  });

  for (const [what, failing, reason] of [['copied', 'backup', 'backup'], ['fetched', 'compose pull', 'download']]) {
    test(`says so when nothing could be ${what}`, async (t) => {
      const it = outdated(t);
      it.change({ failing: [failing] });

      const { output } = await it.run(UPDATER, ['run']);

      assert.deepEqual(said(it), ['failed', reason], output);
      assert.equal(it.state.containers.veyvox.image, 'sha256:new', output);
    });
  }

  test('says so when the new version does not work', async (t) => {
    const it = outdated(t, { broken: true });

    const { output } = await it.run(UPDATER, ['run']);

    assert.deepEqual(said(it), ['failed', 'unhealthy'], output);
    assert.equal(it.state.containers.veyvox.image, 'sha256:new', output);
  });

  test('says why nothing changed', async (t) => {
    const [published, pinned] = [Instance.current(), Instance.current({ env: 'VEYVOX_IMAGE_TAG=2.0.0\n' })];
    t.after(() => [published, pinned].forEach((it) => it.remove()));
    const own = IMAGE.replace('latest', '2.0.0');
    pinned.change({ registry: { [own]: 'sha256:new' }, tags: { [own]: 'sha256:new' } });

    const outputs = await Promise.all([published.run(UPDATER, ['run']), pinned.run(UPDATER, ['run'])]);

    assert.deepEqual(said(published), ['failed', 'download'], outputs[0].output);
    assert.deepEqual(said(pinned), ['failed', 'pinned'], outputs[1].output);
  });

  test('removes a request whatever the server made of it', async (t) => {
    const it = outdated(t);
    it.write(`${REQUEST}/deep/file`, 'x');

    const { output } = await it.run(UPDATER, ['run']);

    assert.ok(!it.has(REQUEST), output);
    assert.deepEqual(said(it), ['done', null]);
  });
});

describe('a version that is not finished', { concurrency: true }, () => {
  const early = (t, ...versions) => {
    const it = Instance.early(...versions);
    t.after(() => it.remove());
    return it;
  };

  test('is followed by the newest one', async (t) => {
    const it = early(t, '2.0.0-beta-9', ['2.0.0-beta-10', '2.0.0-beta-11']);

    const { output } = await it.run(UPDATER, ['run']);

    assert.deepEqual(said(it), ['done', null], output);
    assert.equal(it.state.containers.veyvox.image, 'sha256:2.0.0-beta-11', output);
    assert.match(it.read('.env'), /^DOMAIN=chat\.example\.com\nVEYVOX_IMAGE_TAG=2\.0\.0-beta-11$/m);
    assert.equal(it.read('VERSION'), '2.0.0-beta-11');
  });

  test('is followed by the release, and then by releases only', async (t) => {
    const it = early(t, '2.0.0-beta-9', ['2.0.0']);

    const { output } = await it.run(UPDATER, ['run']);

    assert.deepEqual(said(it), ['done', null], output);
    assert.equal(it.state.containers.veyvox.image, 'sha256:2.0.0', output);
    assert.doesNotMatch(it.read('.env'), /VEYVOX_IMAGE_TAG/);
    assert.equal(it.read('VERSION'), '2.0.0');
  });

  test('comes back when the next one does not work', async (t) => {
    const it = early(t, '2.0.0-beta-9', ['2.0.0-beta-10']);
    const { images } = it.state;
    it.change({ images: { ...images, 'sha256:2.0.0-beta-10': { ...images['sha256:2.0.0-beta-10'], broken: true } } });

    const { output } = await it.run(UPDATER, ['run']);

    assert.deepEqual(said(it), ['failed', 'unhealthy'], output);
    assert.equal(it.state.containers.veyvox.image, 'sha256:2.0.0-beta-9', output);
    assert.equal(it.state.containers.veyvox.health, 'healthy', output);
    assert.match(it.read('.env'), /^VEYVOX_IMAGE_TAG=2\.0\.0-beta-9$/m);
    assert.equal(it.read('VERSION'), '2.0.0-beta-9');
  });

  test('stays when the next one cannot be fetched', async (t) => {
    const it = early(t, '2.0.0-beta-9', ['2.0.0-beta-10']);
    it.change({ failing: ['compose pull'] });

    const { output } = await it.run(UPDATER, ['run']);

    assert.deepEqual(said(it), ['failed', 'download'], output);
    assert.match(it.read('.env'), /^VEYVOX_IMAGE_TAG=2\.0\.0-beta-9$/m);
  });

  test('is told about the next one, and a release is not', async (t) => {
    const [it, released] = [early(t, '2.0.0-beta-9', ['2.0.0-beta-10']), Instance.current()];
    t.after(() => released.remove());
    released.publish(['2.1.0-beta-1', '2.0.0']);

    const [first, second] = await Promise.all([it.run('update.sh', ['--check']), released.run('update.sh', ['--check'])]);

    assert.match(first.output, /Veyvox 2\.0\.0-beta-10 is available/);
    assert.match(second.output, /This is the newest release/);
  });
});
