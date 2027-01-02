/**
 * Makes the package of the arena: `node examples/games/arena/build.mjs <address>` writes `manifest.json`
 * and the bundle into `dist/`, for a server that has them at this address.
 */
import { spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { cpSync, mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const here = dirname(fileURLToPath(import.meta.url));
const root = join(here, '../../..');
const address = (process.argv[2] ?? 'http://localhost:8080').replace(/\/$/, '');

function run(program, args, cwd) {
  const { status, error } = spawnSync(program, args, { cwd, stdio: 'inherit' });
  if (status !== 0) throw error ?? new Error(`${program} ended with ${status}`);
}

const target = process.env.CARGO_TARGET_DIR ?? join(root, 'target');
run('cargo', ['build', '--locked', '-p', 'arena-rules', '--lib', '--profile', 'game-engine', '--target', 'wasm32-unknown-unknown'], root);

const dist = join(here, 'dist');
const bundle = join(dist, 'bundle');
rmSync(dist, { recursive: true, force: true });
mkdirSync(bundle, { recursive: true });
for (const folder of ['server', 'web']) cpSync(join(here, folder), join(bundle, folder), { recursive: true });
cpSync(join(target, 'wasm32-unknown-unknown/game-engine/arena_rules.wasm'), join(bundle, 'web/rules.wasm'));

const manifest = JSON.parse(readFileSync(join(here, 'manifest.json'), 'utf8'));
const name = `${manifest.id}-${manifest.version}.tar.gz`;
// Relative, as some versions of tar take `C:` for another computer.
run('tar', ['-czf', join('..', name), 'server', 'web'], bundle);
const packed = readFileSync(join(dist, name));
manifest.bundle = {
  url: `${address}/${name}`,
  sha256: createHash('sha256').update(packed).digest('hex'),
  sizeBytes: packed.length,
};
writeFileSync(join(dist, 'manifest.json'), `${JSON.stringify(manifest, null, 2)}\n`);
console.log(`${join(dist, 'manifest.json')}: ${packed.length} bytes for ${address}`);
