// Starts Veyvox for working on it: the server with its helper programs on port 3005, and
// the web client with instant reload on 5173. `server` or `web` starts one of them alone.
import { spawn, spawnSync } from 'node:child_process';
import path from 'node:path';

const ROOT = path.resolve(import.meta.dirname, '..');
const SERVER_PORT = '3005';

const wanted = process.argv[2] ?? 'both';
const running = [];

function start(command, args, options = {}) {
  const child = spawn(command, args, { cwd: ROOT, stdio: 'inherit', ...options });
  running.push(child);
  child.on('exit', (code) => stop(code ?? 1));
}

function stop(code) {
  process.exitCode ??= code;
  for (const child of running) {
    child.kill();
  }
}

if (wanted !== 'web') {
  // Builds veyvox-play beside the server too, which looks for it there.
  const { status } = spawnSync('cargo', ['build'], { cwd: ROOT, stdio: 'inherit' });
  if (status !== 0) {
    process.exit(status ?? 1);
  }
  start(path.join(ROOT, 'target/debug/veyvox'), [], { env: { ...process.env, PORT: SERVER_PORT } });
}
if (wanted !== 'server') {
  start(process.execPath, ['node_modules/vite/bin/vite.js'], { cwd: path.join(ROOT, 'packages/web') });
}

process.on('SIGINT', () => stop(0));
process.on('SIGTERM', () => stop(0));
