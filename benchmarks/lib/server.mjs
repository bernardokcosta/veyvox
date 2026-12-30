// A server for one run, on this computer only.
import { spawn } from 'node:child_process';
import fs from 'node:fs';
import net from 'node:net';
import path from 'node:path';
import { until } from '../../crates/page/tests/browser/cdp.mjs';
import { ROOT, mediaProgram, serverProgram, stop } from './programs.mjs';

export const HERE = '127.0.0.1';

function freePort() {
  return new Promise((resolve, reject) => {
    const probe = net.createServer().on('error', reject);
    probe.listen(0, HERE, () => {
      const { port } = probe.address();
      probe.close(() => resolve(port));
    });
  });
}

/** What of a shell the programs need. The rest could change what is measured. */
const FROM_SHELL = /^(path|home|temp|tmp|tmpdir|systemroot|systemdrive|windir|comspec|userprofile|rust_log|wslenv)$/i;

/** @param media settings of `veyvox-media`, or nothing for a server without calls. */
export async function startServer({ directory, secret, media }) {
  const [webPort, metricsPort] = [await freePort(), await freePort()];
  const origin = `http://${HERE}:${webPort}`;
  const settings = {
    HOST: HERE,
    PORT: String(webPort),
    PUBLIC_ORIGIN: origin,
    JWT_SECRET: secret,
    DB_PATH: path.join(directory, 'veyvox.db'),
    UPLOAD_DIR: path.join(directory, 'uploads'),
    VEYVOX_WEB_DIR: path.join(ROOT, 'target/page'),
    VEYVOX_UPDATE_CHECK: 'false',
    METRICS_PORT: String(metricsPort),
    // One person of a benchmark does what many addresses would do.
    DISABLE_RATE_LIMITS: 'true',
    ...(media ? { MEDIA_PROGRAM: mediaProgram(), ...media } : {}),
  };
  const shell = Object.fromEntries(Object.entries(process.env).filter(([name]) => FROM_SHELL.test(name)));
  const log = fs.openSync(path.join(directory, 'server.log'), 'a');
  const child = spawn(serverProgram(), [], { cwd: directory, stdio: ['ignore', log, log], env: { ...shell, ...settings } });
  fs.closeSync(log);

  const metrics = async () => readMetrics(await (await fetch(`http://${HERE}:${metricsPort}/metrics`)).text());
  try {
    await until('the server', async () => (await fetch(`${origin}/api/health`)).ok, 20_000);
  } catch (error) {
    await stop(child);
    throw new Error(`${error.message}\n${fs.readFileSync(path.join(directory, 'server.log'), 'utf8').slice(-2000)}`, { cause: error });
  }
  return { origin, pid: child.pid, metrics, stop: () => stop(child) };
}

/** Numbers by name and labels: `{ 'a_total': 1, 'b{c="d"}': 2 }`. */
export function readMetrics(text) {
  return Object.fromEntries(text.split('\n')
    .filter((line) => line && !line.startsWith('#'))
    .map((line) => {
      const space = line.lastIndexOf(' ');
      return [line.slice(0, space), Number(line.slice(space + 1))];
    }));
}
