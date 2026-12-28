import assert from 'node:assert/strict';
import { describe, test } from 'node:test';

import { Instance, OLD_ENV } from './fixtures/instance.mjs';

const OWN_ENV = { DOMAIN: 'chat.example.com', DEPLOY_MODE: 'proxy', PUBLIC_HOST: '192.0.2.1' };

/** A directory with the files, on a Linux machine that has everything it needs. */
function machine(t, instance = Instance.empty()) {
  t.after(() => instance.remove());
  const programs = {
    uname: 'case "$1" in -m) echo x86_64 ;; *) echo Linux ;; esac',
    ss: 'cat "$FAKE_SS" 2>/dev/null || true',
    ip: 'true',
    curl: 'printf 200',
    openssl: `echo ${'s'.repeat(32)}`,
    getent: 'true',
    dig: 'true',
  };
  for (const [name, body] of Object.entries(programs)) {
    instance.program(name, `#!/usr/bin/env bash\n${body}\n`);
  }
  return instance;
}

describe('install.sh', { concurrency: true }, () => {
  test('sets up an instance and names the ports to open', async (t) => {
    const it = machine(t);

    const { status, output } = await it.run('install.sh', [], { env: OWN_ENV });

    assert.equal(status, 0, output);
    const env = it.read('.env');
    for (const line of [
      'DOMAIN=chat.example.com', 'COMPOSE_FILE=docker-compose.yml:docker-compose.proxy.yml',
      'MEDIA_PORT=50000', 'GAME_PORT=7777', 'GAME_STUN_PORT=7778', 'MEDIA_PUBLIC_HOST=192.0.2.1',
      'GAME_PUBLIC_HOST=192.0.2.1', `JWT_SECRET=${'s'.repeat(32)}`,
      'VEYVOX_INSTALL_CHANNEL=prebuilt',
    ]) {
      assert.ok(env.split('\n').includes(line), `${line}\n---\n${env}`);
    }
    assert.match(output, /50000\/UDP[\s\S]*50000\/TCP[\s\S]*7777\/UDP[\s\S]*7778\/UDP +optional/);
    assert.doesNotMatch(output, /livekit|backspace/i);
    assert.equal(it.state.containers.veyvox.health, 'healthy');
  });

  test('keeps every setting when it runs again', async (t) => {
    const it = machine(t);
    it.write('.env', `JWT_SECRET=${'o'.repeat(32)}\nREGISTRATION_OPEN=false\nBACKUP_INTERVAL_HOURS=6\nMEDIA_PORT=50100\n`);

    const { status, output } = await it.run('install.sh', [], { env: OWN_ENV });

    assert.equal(status, 0, output);
    const lines = it.read('.env').split('\n');
    for (const line of [
      `JWT_SECRET=${'o'.repeat(32)}`, 'REGISTRATION_OPEN=false',
      'BACKUP_INTERVAL_HOURS=6', 'MEDIA_PORT=50100',
    ]) {
      assert.equal(lines.filter((other) => other === line).length, 1, line);
    }
  });

  test('sends an instance of 1.x to update.sh', async (t) => {
    const old = Instance.of1x();
    const files = Instance.empty();
    t.after(() => files.remove());
    for (const name of ['install.sh', 'scripts/ops/common.sh', 'scripts/ops/from-1.x.sh']) {
      old.write(name, files.read(name));
    }
    const it = machine(t, old);

    const { status, output } = await it.run('install.sh', [], { env: OWN_ENV });

    assert.equal(status, 1, output);
    assert.match(output, /\.\/update\.sh brings it/);
    assert.equal(it.read('.env'), OLD_ENV);
    assert.deepEqual(it.state.changes, []);
  });

  test('takes over the settings of 1.x where its containers are gone', async (t) => {
    const it = machine(t);
    it.write('.env', OLD_ENV);
    it.write('data/backspace.db', 'legacy\none\n');

    const { status, output } = await it.run('install.sh', [], { env: OWN_ENV });

    assert.equal(status, 0, output);
    assert.equal(it.read('.env.1.x'), OLD_ENV);
    assert.match(it.read('.env'), /^VEYVOX_SOURCE_URL=https:\/\/example\.com\/fork\?a=1&b=\$HOME$/m);
    assert.doesNotMatch(it.read('.env'), /BACKSPACE_|LIVEKIT/);
    assert.equal(it.read('data/veyvox.db'), 'current\none\n');
  });

  test('stops before it writes anything when a port for voice is taken', async (t) => {
    const it = machine(t);
    it.program('ss', '#!/usr/bin/env bash\necho "udp UNCONN 0 0 0.0.0.0:50000 0.0.0.0:*"\n');

    const { status, output } = await it.run('install.sh', [], { env: OWN_ENV });

    assert.equal(status, 1, output);
    assert.match(output, /Port 50000 is in use/);
    assert.equal(it.has('.env'), false);
  });

  test('sees a taken port on a machine with thousands of others', async (t) => {
    const it = machine(t);
    it.program('ss', '#!/usr/bin/env bash\necho "udp UNCONN 0 0 0.0.0.0:50000 0.0.0.0:*"\nfor port in {10000..30000}; do echo "tcp LISTEN 0 0 127.0.0.1:$port 0.0.0.0:*"; done\n');

    const { status, output } = await it.run('install.sh', [], { env: OWN_ENV });

    assert.equal(status, 1, output);
    assert.match(output, /Port 50000 is in use/);
  });
});
