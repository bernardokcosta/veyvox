// Starts Veyvox for working on it: builds the page and the server with its helper programs,
// and runs the server on port 3005. `server` leaves the page out. `web` builds only that: a
// server that already runs delivers the new one.
import { spawn, spawnSync } from 'node:child_process';
import path from 'node:path';

const ROOT = path.resolve(import.meta.dirname, '..');
const SERVER_PORT = '3005';
const TARGET = process.env.CARGO_TARGET_DIR ?? path.join(ROOT, 'target');

const wanted = process.argv[2] ?? 'both';

function cargo(...args) {
  const { status } = spawnSync('cargo', args, { cwd: ROOT, stdio: 'inherit' });
  if (status !== 0) {
    process.exit(status ?? 1);
  }
}

if (wanted !== 'server') {
  cargo('run', '-p', 'veyvox-page', '--', 'target/page', '--fast');
}
if (wanted !== 'web') {
  // The server looks for veyvox-play beside itself.
  cargo('build', '-p', 'veyvox', '-p', 'veyvox-play');
  const server = spawn(path.join(TARGET, 'debug/veyvox'), [], {
    cwd: ROOT, stdio: 'inherit', env: { ...process.env, PORT: SERVER_PORT },
  });
  server.on('exit', (code) => { process.exitCode = code ?? 1; });
  for (const signal of ['SIGINT', 'SIGTERM']) {
    process.on(signal, () => server.kill());
  }
}
