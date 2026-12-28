// What has to agree between the image, Compose, the scripts and the program in them.

import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import test from 'node:test';

import { readBuildYaml } from './desktop-release-assets.mjs';

const ROOT = path.resolve(import.meta.dirname, '..');
const read = (name) => fs.readFileSync(path.join(ROOT, name), 'utf8').replaceAll('\r\n', '\n');
const dockerfile = read('Dockerfile');
const service = readBuildYaml(read('docker-compose.yml')).services.veyvox;

test('the image is compiled with the toolchain of the repository', () => {
  const channel = /channel = "([^"]+)"/.exec(read('rust-toolchain.toml'))[1];
  const used = [...dockerfile.matchAll(/^FROM rust:([\d.]+)-/gm)].map((match) => match[1]);

  assert.deepEqual(used, [channel, channel]);
});

test('every base of the image is pinned by its digest', () => {
  const bases = [...dockerfile.matchAll(/^FROM (\S+)/gm)].map((match) => match[1]);

  assert.equal(bases.length, 4);
  for (const base of bases) {
    assert.match(base, /@sha256:[0-9a-f]{64}$/);
  }
});

test('the web client is built with the pnpm of the repository', () => {
  const pnpm = JSON.parse(read('package.json')).packageManager.split('+')[0];

  assert.ok(dockerfile.includes(`corepack prepare ${pnpm} --activate`), pnpm);
});

test('what ships has no compiler, Node or package manager of its own', () => {
  const runtime = dockerfile.slice(dockerfile.indexOf(' AS runtime'));

  assert.match(runtime, /^COPY --from=server \/out\/ \.\/$/m);
  assert.doesNotMatch(runtime, /\b(?:node|pnpm|npm|cargo|g\+\+|python3)\b/);
});

test('proxies that say backspace:3000 still reach the server', () => {
  assert.equal(service.container_name, 'veyvox');
  assert.deepEqual(service.networks.internal.aliases, ['backspace']);
});

test('the server can write to its data only and has no more rights than its entrypoint needs', () => {
  assert.equal(service.read_only, true);
  assert.deepEqual(service.volumes, ['./data:/app/data']);
  assert.deepEqual(service.cap_drop, ['ALL']);
  assert.deepEqual(service.cap_add, ['CHOWN', 'DAC_OVERRIDE', 'SETGID', 'SETUID']);
  assert.deepEqual(service.security_opt, ['no-new-privileges:true']);
});

test('the ports that clients connect to directly are published', () => {
  const ports = service.ports.map((port) => port.replaceAll(/\$\{\w+:-(?:\$\{\w+:-)?(\d+)\}+/g, '$1'));

  assert.deepEqual(ports, ['50000-50000:50000-50000/udp', '50000-50000:50000-50000/tcp', '7777:7777/udp', '7778:7778/udp']);
});

test('one image name is published, pulled and documented', () => {
  const name = 'ghcr.io/bernardokcosta/veyvox';

  assert.equal(service.image, `\${VEYVOX_IMAGE:-${name}}:\${VEYVOX_IMAGE_TAG:-latest}`);
  const workflow = read('.github/workflows/docker-publish.yml');
  assert.ok(workflow.includes(`IMAGE: ${name}\n`));
  for (const required of ['ubuntu-24.04-arm', 'sbom: true', 'provenance: true', 'VEYVOX_COMMIT', 'org.opencontainers.image.source=https://github.com/bernardokcosta/veyvox']) {
    assert.ok(workflow.includes(required), required);
  }
  assert.doesNotMatch(workflow, /setup-qemu/);
});

test('the update.sh that the road from 1.x is tested with is the one of 1.18.7', () => {
  const old = read('scripts/fixtures/update-1.18.7.sh');

  assert.match(old, /^SERVICE="backspace"$/m);
  assert.match(old, /^elif \.\/backup\.sh; then$/m);
});

test('what people put before or after the site in the Caddyfile survives the update from 1.18', () => {
  const lines = read('Caddyfile').trimEnd().split('\n');

  // Git merges their additions as long as the lines next to them stay as they were in
  // 1.18, whatever the first one says.
  assert.deepEqual(lines.slice(0, 4), [
    '# Backspace — Caddy reverse proxy configuration',
    '# DOMAIN is read from the container environment (set via docker-compose.yml)',
    '',
    '{$DOMAIN} {',
  ]);
  assert.equal(lines.at(-1), '}');
});
