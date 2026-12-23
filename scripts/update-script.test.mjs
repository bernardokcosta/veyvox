import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import test from 'node:test';

const ROOT = path.resolve(import.meta.dirname, '..');

// A stand-in for docker with one container and one image tag, kept in files.
const DOCKER = `#!/usr/bin/env bash
cd "$FAKE_STATE"
echo "$*" >> calls
case "$*" in
  "compose config --services") echo backspace ;;
  "compose config --images backspace") echo veyvox:test ;;
  "ps --format {{.Names}}") echo backspace ;;
  "exec backspace node"*) cat "version-$(sed s/sha256:// running)" ;;
  "inspect --format {{.Image}} backspace") cat running ;;
  "inspect --format {{.Config.Image}} backspace") echo veyvox:test ;;
  "inspect --format {{if .State.Health}}"*) echo healthy ;;
  "image inspect --format {{.Id}} veyvox:test") if [[ ! -f unreadable ]]; then cat tag; fi ;;
  "compose build"*|"compose pull backspace") cp fetched tag ;;
  "compose up -d backspace") if [[ ! -f stuck ]]; then cp tag running; fi ;;
  "tag "*) printf 'sha256:%s' "$2" > tag ;;
esac
`;

function update({ fetched = 'sha256:new', versions, channel = 'source', flags = [] }) {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'veyvox-update-'));
  const state = path.join(dir, 'state');
  fs.mkdirSync(state);
  fs.copyFileSync(path.join(ROOT, 'update.sh'), path.join(dir, 'update.sh'));
  fs.writeFileSync(path.join(dir, '.env'), `BACKSPACE_INSTALL_CHANNEL=${channel}\n`);
  fs.writeFileSync(path.join(dir, 'docker-compose.yml'), '');
  fs.writeFileSync(path.join(state, 'docker'), DOCKER, { mode: 0o755 });
  for (const [name, value] of Object.entries({ running: 'sha256:old', tag: 'sha256:old', fetched })) fs.writeFileSync(path.join(state, name), value);
  for (const [image, version] of Object.entries(versions)) fs.writeFileSync(path.join(state, `version-${image}`), version);
  for (const flag of flags) fs.writeFileSync(path.join(state, flag), '');
  try {
    const result = spawnSync('bash', ['update.sh', '--yes', '--no-backup'], {
      cwd: dir, encoding: 'utf8', timeout: 30_000,
      env: { ...process.env, FAKE_STATE: state.replaceAll('\\', '/'), PATH: `${state}${path.delimiter}${process.env.PATH}` },
    });
    return {
      status: result.status, output: result.stdout + result.stderr,
      running: fs.readFileSync(path.join(state, 'running'), 'utf8'), calls: fs.readFileSync(path.join(state, 'calls'), 'utf8'),
    };
  } finally {
    fs.rmSync(dir, { recursive: true, force: true, maxRetries: 5 });
  }
}

test('a source build of newer commits with the same version is kept', () => {
  const run = update({ versions: { old: '1.0.0', new: '1.0.0' } });
  assert.equal(run.status, 0, run.output);
  assert.equal(run.running, 'sha256:new');
  assert.match(run.output, /newer build of version 1\.0\.0/);
});

test('a new version is reported as before', () => {
  const run = update({ versions: { old: '1.0.0', new: '1.1.0' }, channel: 'prebuilt' });
  assert.equal(run.status, 0, run.output);
  assert.match(run.output, /Updated from 1\.0\.0 to 1\.1\.0/);
});

test('an unchanged image restarts nothing', () => {
  const run = update({ fetched: 'sha256:old', versions: { old: '1.0.0' } });
  assert.equal(run.status, 0, run.output);
  assert.doesNotMatch(run.calls, /compose up/);
});

test('a container still on the old image is a failed update', () => {
  const run = update({ versions: { old: '1.0.0', new: '1.1.0' }, flags: ['stuck'] });
  assert.equal(run.status, 1, run.output);
  assert.match(run.output, /does not run the new image/);
  assert.match(run.calls, /^tag old veyvox:test$/m);
});

test('the version decides when the fetched image cannot be read', () => {
  const run = update({ versions: { old: '1.0.0', new: '1.0.0' }, flags: ['unreadable'] });
  assert.equal(run.status, 1, run.output);
  assert.equal(run.running, 'sha256:old');
});
