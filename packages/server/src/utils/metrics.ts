import { createHash, timingSafeEqual } from 'node:crypto';
import fs from 'node:fs';
import http from 'node:http';
import { monitorEventLoopDelay } from 'node:perf_hooks';
import type { ClientEvent } from '@veyvox/shared';
import { listSnapshots, type SnapshotReason } from './backup.js';

/**
 * Optional Prometheus metrics, off unless `METRICS_PORT` is set.
 *
 * They are served by their own listener and never by a route of the app, so no
 * reverse proxy in front of the app port can expose them by accident. The text
 * format is written by hand: it is small, and a client library would be a
 * runtime dependency for every instance to serve the few that scrape.
 *
 * Every label comes from a closed vocabulary (event types, route templates,
 * status classes, snapshot reasons). Nothing here may ever carry a user, space
 * or channel id, a name, an address or a raw URL.
 *
 * While metrics are off the `record*` functions return at once and no timer,
 * hook or histogram exists.
 */

// Keyed by type so a client event added to the contract fails the build here
// until it has a label. Anything a client makes up is counted as `other`.
const CLIENT_EVENTS: Record<ClientEvent['type'], true> = {
  auth: true, message_create: true, message_edit: true, message_delete: true, channel_poke: true,
  typing_start: true, presence_update: true, voice_join: true, voice_leave: true,
  dm_message_create: true, dm_typing_start: true, dm_message_edit: true, dm_message_delete: true,
  reaction_add: true, reaction_remove: true, channel_ack: true, mark_unread: true,
  dm_call_start: true, dm_call_accept: true, dm_call_reject: true, dm_call_end: true,
  voice_status: true, voice_space_mute: true, voice_space_deafen: true, voice_move: true,
  voice_disconnect: true, activity_update: true, ping: true,
};
const WS_EVENT_LABELS = new Set<string>([...Object.keys(CLIENT_EVENTS), 'bot_voice_join', 'bot_voice_leave']);

const HTTP_METHODS = new Set(['GET', 'HEAD', 'POST', 'PUT', 'PATCH', 'DELETE', 'OPTIONS']);
const HTTP_BUCKETS_SECONDS = [0.005, 0.025, 0.1, 0.25, 0.5, 1, 2.5, 10] as const;
const EVENT_LOOP_RESOLUTION_MS = 20;

interface HttpSeries { labels: string; buckets: number[]; sum: number; count: number }

interface State {
  wsEvents: Map<string, number>;
  http: Map<string, HttpSeries>;
  eventLoop: ReturnType<typeof monitorEventLoopDelay>;
  backups: { succeeded: number; failed: number; lastSeconds: number | null };
}

let state: State | null = null;

/** Count one message received on an authenticated socket. */
export function recordWsEvent(type: unknown): void {
  if (!state) return;
  const label = typeof type === 'string' && WS_EVENT_LABELS.has(type) ? type : 'other';
  state.wsEvents.set(label, (state.wsEvents.get(label) ?? 0) + 1);
}

/**
 * `route` is the registered template (`/api/channels/:id/messages`), undefined
 * when nothing matched. Built web files are registered one route per file, with
 * names that change every release, so they share one label.
 */
export function recordHttpRequest(method: string, route: string | undefined, statusCode: number, milliseconds: number): void {
  if (!state) return;
  // Its response ends when the socket closes: that is a session, not a request.
  if (route === '/ws') return;
  const template = route === undefined ? 'unmatched' : route.startsWith('/api/') ? route : 'static';
  const labels = `method="${HTTP_METHODS.has(method) ? method : 'OTHER'}",route="${escapeLabel(template)}",status="${statusClass(statusCode)}"`;
  let series = state.http.get(labels);
  if (!series) {
    series = { labels, buckets: HTTP_BUCKETS_SECONDS.map(() => 0), sum: 0, count: 0 };
    state.http.set(labels, series);
  }
  const seconds = milliseconds / 1000;
  const bucket = HTTP_BUCKETS_SECONDS.findIndex(limit => seconds <= limit);
  if (bucket >= 0) series.buckets[bucket] = (series.buckets[bucket] ?? 0) + 1;
  series.sum += seconds;
  series.count += 1;
}

/** `seconds` covers the whole child process, start included. */
export function recordScheduledBackup(ok: boolean, seconds: number): void {
  if (!state) return;
  state.backups[ok ? 'succeeded' : 'failed'] += 1;
  if (ok) state.backups.lastSeconds = seconds;
}

function statusClass(statusCode: number): string {
  const hundreds = Math.floor(statusCode / 100);
  return hundreds >= 1 && hundreds <= 5 ? `${hundreds}xx` : 'other';
}

function escapeLabel(value: string): string {
  return value.replace(/\\/g, '\\\\').replace(/"/g, '\\"').replace(/\n/g, '\\n');
}

function fileSize(file: string): number {
  try {
    return fs.statSync(file).size;
  } catch {
    return 0; // No WAL yet, or it was just folded into the database.
  }
}

type Sample = [suffix: string, value: number];

function family(name: string, type: 'counter' | 'gauge' | 'histogram', help: string, samples: Sample[]): string {
  return `# HELP ${name} ${help}\n# TYPE ${name} ${type}\n`
    + samples.map(([suffix, value]) => `${name}${suffix} ${value}\n`).join('');
}

export interface MetricsSources {
  version: string;
  dbPath: string;
  /** Read at scrape time only. */
  webSocketConnections: () => { sockets: number; users: number };
  gamePlugins: () => { starts: number; crashes: number };
}

/** The whole exposition, in Prometheus text format 0.0.4. */
export function renderMetrics(sources: MetricsSources): string {
  if (!state) return '';
  const { sockets, users } = sources.webSocketConnections();
  const games = sources.gamePlugins();
  const memory = process.memoryUsage();
  const cpu = process.cpuUsage();
  const loop = state.eventLoop;
  // An interval with no sample yet reads NaN or a sentinel maximum.
  const loopSeconds = (nanoseconds: number): number =>
    loop.count > 0 && Number.isFinite(nanoseconds) ? nanoseconds / 1e9 : 0;

  const http: Sample[] = [];
  for (const series of state.http.values()) {
    let cumulative = 0;
    HTTP_BUCKETS_SECONDS.forEach((limit, index) => {
      cumulative += series.buckets[index] ?? 0;
      http.push([`_bucket{${series.labels},le="${limit}"}`, cumulative]);
    });
    http.push([`_bucket{${series.labels},le="+Inf"}`, series.count]);
    http.push([`_sum{${series.labels}}`, series.sum]);
    http.push([`_count{${series.labels}}`, series.count]);
  }

  // Read from the directory, so manual and pre-migration snapshots, written by
  // other processes or before this listener existed, are counted as well.
  const newest = new Map<SnapshotReason, { mtimeMs: number; bytes: number }>();
  for (const snapshot of listSnapshots()) {
    if (!newest.has(snapshot.reason)) newest.set(snapshot.reason, snapshot);
  }
  const snapshots = [...newest];

  const text = [
    family('veyvox_build_info', 'gauge', 'Running version.', [[`{version="${escapeLabel(sources.version)}"}`, 1]]),
    family('veyvox_ws_connections', 'gauge', 'Authenticated WebSocket connections.', [['', sockets]]),
    family('veyvox_ws_connected_users', 'gauge', 'Accounts with at least one WebSocket connection.', [['', users]]),
    family('veyvox_ws_events_total', 'counter', 'Messages received on authenticated WebSockets, by type.',
      [...state.wsEvents].map(([type, count]): Sample => [`{type="${type}"}`, count])),
    family('veyvox_http_request_duration_seconds', 'histogram', 'HTTP request duration by route template.', http),
    family('veyvox_event_loop_delay_seconds', 'gauge',
      `Event loop delay since the previous scrape, sampled every ${EVENT_LOOP_RESOLUTION_MS} ms (an idle server reads about that much).`, [
        ['{quantile="0.5"}', loopSeconds(loop.percentile(50))],
        ['{quantile="0.95"}', loopSeconds(loop.percentile(95))],
        ['{quantile="0.99"}', loopSeconds(loop.percentile(99))],
        ['{quantile="1"}', loopSeconds(loop.max)],
      ]),
    family('veyvox_game_plugin_starts_total', 'counter', 'Game plugin starts.', [['', games.starts]]),
    family('veyvox_game_plugin_crashes_total', 'counter', 'Game plugins that stopped unexpectedly.', [['', games.crashes]]),
    family('process_cpu_seconds_total', 'counter', 'User and system CPU time.', [['', (cpu.user + cpu.system) / 1e6]]),
    family('process_resident_memory_bytes', 'gauge', 'Resident memory.', [['', memory.rss]]),
    family('process_start_time_seconds', 'gauge', 'Process start, Unix time.', [['', Math.round(Date.now() / 1000 - process.uptime())]]),
    family('veyvox_heap_used_bytes', 'gauge', 'JavaScript heap in use.', [['', memory.heapUsed]]),
    family('veyvox_external_memory_bytes', 'gauge', 'Memory of native objects bound to JavaScript, buffers included.', [['', memory.external]]),
    family('veyvox_db_size_bytes', 'gauge', 'SQLite database file size.', [['', fileSize(sources.dbPath)]]),
    family('veyvox_db_wal_size_bytes', 'gauge', 'SQLite write-ahead log file size.', [['', fileSize(`${sources.dbPath}-wal`)]]),
    family('veyvox_backup_last_success_timestamp_seconds', 'gauge', 'Newest snapshot on disk by reason, Unix time.',
      snapshots.map(([reason, snapshot]): Sample => [`{reason="${reason}"}`, Math.round(snapshot.mtimeMs / 1000)])),
    family('veyvox_backup_last_size_bytes', 'gauge', 'Size of the newest snapshot on disk by reason.',
      snapshots.map(([reason, snapshot]): Sample => [`{reason="${reason}"}`, snapshot.bytes])),
    family('veyvox_backup_scheduled_total', 'counter', 'Scheduled snapshots finished since start, by result.', [
      ['{result="success"}', state.backups.succeeded],
      ['{result="failure"}', state.backups.failed],
    ]),
    ...(state.backups.lastSeconds === null ? [] : [
      family('veyvox_backup_scheduled_duration_seconds', 'gauge', 'Duration of the last successful scheduled snapshot, process start included.',
        [['', state.backups.lastSeconds]]),
    ]),
  ].join('');
  loop.reset();
  return text;
}

/** Compared as digests: equal lengths for `timingSafeEqual`, and no length leak. */
function tokenMatches(header: string | undefined, token: string): boolean {
  const digest = (value: string): Buffer => createHash('sha256').update(value).digest();
  return timingSafeEqual(digest(header ?? ''), digest(`Bearer ${token}`));
}

export interface MetricsListenerOptions {
  port: number;
  host: string;
  token: string | undefined;
}

export interface MetricsServer {
  port: number;
  close: () => Promise<void>;
}

/** Start collecting and listen. Rejects when the address cannot be bound, leaving metrics off. */
export async function startMetricsServer(options: MetricsListenerOptions, sources: MetricsSources): Promise<MetricsServer> {
  if (state) throw new Error('Metrics are already running');
  const server = http.createServer((request, response) => {
    if (options.token && !tokenMatches(request.headers.authorization, options.token)) {
      response.writeHead(401, { 'WWW-Authenticate': 'Bearer', 'Content-Type': 'text/plain' }).end('Unauthorized\n');
      return;
    }
    if (request.method !== 'GET' || request.url?.split('?', 1)[0] !== '/metrics') {
      response.writeHead(404, { 'Content-Type': 'text/plain' }).end('Not found\n');
      return;
    }
    try {
      const body = renderMetrics(sources);
      response.writeHead(200, { 'Content-Type': 'text/plain; version=0.0.4; charset=utf-8', 'Cache-Control': 'no-store' }).end(body);
    } catch (err) {
      console.error('[metrics] scrape failed:', err);
      response.writeHead(500, { 'Content-Type': 'text/plain' }).end('Scrape failed\n');
    }
  });

  await new Promise<void>((resolve, reject) => {
    server.once('error', reject);
    server.listen(options.port, options.host, () => {
      server.off('error', reject);
      resolve();
    });
  });

  const eventLoop = monitorEventLoopDelay({ resolution: EVENT_LOOP_RESOLUTION_MS });
  eventLoop.enable();
  state = { wsEvents: new Map(), http: new Map(), eventLoop, backups: { succeeded: 0, failed: 0, lastSeconds: null } };

  const address = server.address();
  return {
    port: typeof address === 'object' && address ? address.port : options.port,
    close: async () => {
      eventLoop.disable();
      state = null;
      server.closeAllConnections();
      await new Promise<void>(resolve => { server.close(() => resolve()); });
    },
  };
}
