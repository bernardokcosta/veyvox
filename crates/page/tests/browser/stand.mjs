// A server of its own for the end-to-end tests, and a line to it that can be cut.
import { spawn } from 'node:child_process';
import { randomBytes } from 'node:crypto';
import fs from 'node:fs';
import net from 'node:net';
import os from 'node:os';
import path from 'node:path';
import { endWithUs, until } from './cdp.mjs';

const ROOT = path.resolve(import.meta.dirname, '../../../..');
const LOCALHOST = '127.0.0.1';

function serverProgram() {
  if (process.env.VEYVOX_BIN) return process.env.VEYVOX_BIN;
  const name = process.platform === 'win32' ? 'veyvox.exe' : 'veyvox';
  const built = ['debug', 'release'].map((profile) => path.join(ROOT, 'target', profile, name)).find((file) => fs.existsSync(file));
  if (!built) throw new Error('No server to test with. Run `cargo build -p veyvox`, or name one in VEYVOX_BIN.');
  return built;
}

/** Where the server finds the engine of games in JavaScript, if it was built and is not beside it. */
function gameEngine(program) {
  const built = path.join(path.dirname(program), '../wasm32-wasip1/game-engine/veyvox-game-js.wasm');
  return fs.existsSync(built) ? { GAME_ENGINE: built } : {};
}

function freePort() {
  return new Promise((resolve, reject) => {
    const probe = net.createServer().on('error', reject);
    probe.listen(0, LOCALHOST, () => {
      const { port } = probe.address();
      probe.close(() => resolve(port));
    });
  });
}

/** What passes between the browsers and the server. */
async function openLine(target) {
  const sockets = new Set();
  let isCut = false;

  const listener = net.createServer((client) => {
    if (isCut) {
      client.destroy();
      return;
    }

    const server = net.connect(target, LOCALHOST);
    for (const [socket, other] of [[client, server], [server, client]]) {
      sockets.add(socket);
      socket.on('error', () => {});
      socket.on('close', () => {
        sockets.delete(socket);
        other.destroy();
      });
      socket.pipe(other);
    }
  });
  await new Promise((resolve) => { listener.listen(0, LOCALHOST, resolve); });

  const drop = () => {
    for (const socket of sockets) socket.destroy();
  };
  return {
    origin: `http://${LOCALHOST}:${listener.address().port}`,
    cut() {
      isCut = true;
      drop();
    },
    mend() {
      isCut = false;
    },
    close() {
      listener.close();
      drop();
    },
  };
}

/** Asks the server something with the token of a person. */
export async function ask(origin, path, { method = 'GET', body, token } = {}) {
  const response = await fetch(`${origin}/api${path}`, {
    method,
    body: body && JSON.stringify(body),
    headers: { ...(body && { 'content-type': 'application/json' }), ...(token && { authorization: `Bearer ${token}` }) },
  });
  const text = await response.text();
  if (!response.ok) throw new Error(`${method} ${path}: ${response.status} ${text}`);
  return text && JSON.parse(text);
}

/** Starts the server on an empty directory, which goes away with `close`. */
export async function openStand() {
  const program = serverProgram();
  const directory = fs.mkdtempSync(path.join(os.tmpdir(), 'veyvox-e2e-'));
  const port = await freePort();
  const line = await openLine(port);
  const origin = `http://${LOCALHOST}:${port}`;
  const environment = {
    ...gameEngine(program),
    ...process.env,
    JWT_SECRET: randomBytes(32).toString('hex'),
    HOST: LOCALHOST,
    PORT: String(port),
    PUBLIC_ORIGIN: line.origin,
    DB_PATH: path.join(directory, 'veyvox.db'),
    UPLOAD_DIR: path.join(directory, 'uploads'),
    VEYVOX_WEB_DIR: process.env.VEYVOX_WEB_DIR ?? path.join(ROOT, 'target/page'),
    VEYVOX_UPDATE_CHECK: 'false',
    DISABLE_RATE_LIMITS: 'true',
    GAMES_FROM_THIS_MACHINE: 'true',
  };
  const log = fs.openSync(path.join(directory, 'server.log'), 'a');
  let server;

  const start = async () => {
    server = endWithUs(spawn(program, [], { cwd: directory, stdio: ['ignore', log, log], env: environment }));
    await until('the server', async () => (await fetch(`${origin}/api/health`)).ok, 20_000);
  };
  const stop = async () => {
    if (!server || server.exitCode !== null || server.signalCode !== null) return;
    const ended = new Promise((resolve) => { server.once('exit', resolve); });
    server.kill();
    await ended;
  };

  await start();
  return {
    /** Straight to the server. */
    origin,
    /** The way of the browsers. */
    line,
    directory,
    async restart() {
      await stop();
      await start();
    },
    async close() {
      line.close();
      await stop();
      fs.closeSync(log);
      // On Windows a browser holds its profile for a moment after it closed.
      await until('the directory to be let go', async () => {
        await fs.promises.rm(directory, { recursive: true, force: true });
        return true;
      }, 30_000).catch(({ message }) => console.warn(message));
    },
  };
}
