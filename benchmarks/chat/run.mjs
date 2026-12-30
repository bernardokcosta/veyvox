// Many people in a chat, simulated by k6 against a server that was started for it.
import { spawn } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import { performance } from 'node:perf_hooks';
import { sleep } from '../../crates/page/tests/browser/cdp.mjs';
import { copyData } from '../lib/data.mjs';
import { watchComputer } from '../lib/environment.mjs';
import { round } from '../lib/numbers.mjs';
import { readProcess, used } from '../lib/processes.mjs';
import { startServer } from '../lib/server.mjs';

/** What people do. `ramp` is `steady` with more and more of them. */
export const CHAT_SCENARIOS = ['idle', 'steady', 'channel', 'groups', 'reconnect', 'lost-answer', 'ramp'];
const SCRIPT = path.join(import.meta.dirname, 'chat.k6.mjs');
const SECOND = 1000;
const WAVE_SECONDS = 10;
/** What starting up needed is given back by then. */
const SETTLED_MS = 2_000;
const RAMP_STEPS = 5;
/** From here on more people do not only cost more, they wait longer. */
const SLOWER_TIMES = 4;
const SLOWER_MS = 50;

const time = (metric) => (metric?.values.count ? {
  count: metric.values.count, p50: round(metric.values.med), p95: round(metric.values['p(95)']), p99: round(metric.values['p(99)']), max: round(metric.values.max),
} : null);
const count = (metric) => metric?.values.count ?? 0;

/** What k6 says at its end, in the words of the report. */
export function readSummary({ metrics }, seconds) {
  return {
    readyMs: time(metrics.ready_ms),
    acknowledgedMs: time(metrics.acknowledged_ms),
    deliveredMs: time(metrics.delivered_ms),
    historyMs: time(metrics.history_ms),
    backMs: time(metrics.back_ms),
    syncedMs: time(metrics.synced_ms),
    sentPerSecond: round(count(metrics.sent) / seconds),
    receivedPerSecond: round(count(metrics.received) / seconds),
    receivedMbitPerSecond: round(count(metrics.received_bytes) * 8 / 1e6 / seconds),
    disconnected: count(metrics.disconnected),
    missing: count(metrics.missing),
    doubled: count(metrics.doubled),
    failedPercent: round(100 * (metrics.failed?.values.rate ?? 0), 3),
  };
}

/** Whether people could go on like this, compared with the smallest number of them. */
export function isStable(result, first) {
  if (result.failedPercent > 0 || result.missing > 0 || result.disconnected > 0) return false;
  const [now, then] = [result.deliveredMs?.p95 ?? 0, first.deliveredMs?.p95 ?? 0];
  return now <= Math.max(then * SLOWER_TIMES, then + SLOWER_MS);
}

export async function measureChat(data, setup) {
  if (!CHAT_SCENARIOS.includes(setup.scenario)) throw new Error(`--scenario knows ${CHAT_SCENARIOS.join(', ')}`);
  if (setup.clients > data.people.length) throw new Error(`Prepare ${setup.clients} people or more`);
  if (setup.scenario !== 'ramp') return measureOnce(data, setup);

  const levels = [];
  for (let step = 1; step <= RAMP_STEPS; step += 1) {
    const clients = Math.ceil(setup.clients * step / RAMP_STEPS);
    const result = await measureOnce(data, { ...setup, scenario: 'steady', clients });
    levels.push({ clients, isStable: isStable(result, levels[0] ?? result), ...result });
    // More would only show how it fails, on a computer that somebody may be using.
    if (!levels.at(-1).isStable) break;
  }
  return {
    lastStableClients: levels.findLast((level) => level.isStable)?.clients ?? 0,
    computerBusyPercent: Math.max(...levels.map(({ computerBusyPercent }) => computerBusyPercent)),
    levels,
  };
}

async function measureOnce(data, setup) {
  const seconds = setup.scenario === 'reconnect' ? setup.waves * WAVE_SECONDS : setup.seconds;
  const copy = copyData(data);
  let server;
  let k6;
  try {
    const sessions = path.join(copy.directory, 'sessions.json');
    const out = path.join(copy.directory, 'k6.json');
    fs.writeFileSync(sessions, JSON.stringify({ people: data.people, channelIds: data.channelIds }), { mode: 0o600 });
    server = await startServer({ directory: copy.directory, secret: data.secret });
    await sleep(SETTLED_MS);
    const empty = await readProcess(server.pid);

    k6 = spawn(process.env.K6 ?? 'k6', ['run', '--quiet', '--no-usage-report', ...Object.entries({
      ORIGIN: server.origin, SCENARIO: setup.scenario, DATA: sessions, OUT: out, CLIENTS: setup.clients, WARMUP: setup.warmup,
      SECONDS: seconds, EVERY: setup.every, HISTORY: setup.history, WAVES: setup.waves,
    }).flatMap(([name, value]) => ['-e', `${name}=${value}`]), SCRIPT], { stdio: ['ignore', 'ignore', 'inherit'] });
    const ended = new Promise((resolve, reject) => {
      k6.once('error', () => reject(new Error('k6 is not there. Install it (https://grafana.com/docs/k6/latest/set-up/install-k6/) or name it in K6.')));
      k6.once('exit', resolve);
    });

    await Promise.race([sleep(setup.warmup * SECOND), ended]);
    const howBusy = watchComputer();
    const read = async () => ({ at: performance.now(), server: await readProcess(server.pid), k6: k6.exitCode === null ? await readProcess(k6.pid) : null, metrics: await server.metrics() });
    const before = await read();
    await Promise.race([sleep(seconds * SECOND), ended]);
    const after = await read();
    const computerBusyPercent = howBusy();
    // Not zero means that a threshold of the script was missed, which its numbers say too.
    await ended;
    if (!fs.existsSync(out)) throw new Error('k6 ended without a summary');

    const took = (after.at - before.at) / SECOND;
    const grew = (name) => after.metrics[name] - before.metrics[name];
    return {
      ...readSummary(JSON.parse(fs.readFileSync(out, 'utf8')), seconds),
      computerBusyPercent,
      server: used(before.server, after.server, took),
      // While people write, memory is about messages too.
      serverKiBPerConnection: setup.scenario === 'idle' ? round((after.server.memoryMiB - empty.memoryMiB) * 1024 / setup.clients, 1) : null,
      loadGenerator: before.k6 && after.k6 ? used(before.k6, after.k6, took) : null,
      database: {
        writesPerSecond: round(grew('veyvox_db_writes_total') / took),
        writesPerTransaction: round(grew('veyvox_db_writes_total') / Math.max(1, grew('veyvox_db_transactions_total'))),
        waiting: after.metrics.veyvox_db_writes_waiting,
        logMiB: round(after.metrics.veyvox_db_wal_size_bytes / 2 ** 20),
      },
    };
  } finally {
    k6?.kill();
    await server?.stop();
    await copy.remove();
  }
}
