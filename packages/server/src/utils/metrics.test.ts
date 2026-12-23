import { afterEach, describe, expect, it, vi } from 'vitest';
import http from 'node:http';

vi.mock('./backup.js', () => ({
  listSnapshots: () => [
    { path: 'b', reason: 'manual', bytes: 20, mtimeMs: 2_000 },
    { path: 'a', reason: 'manual', bytes: 10, mtimeMs: 1_000 },
  ],
}));

import {
  recordHttpRequest, recordScheduledBackup, recordWsEvent, renderMetrics, startMetricsServer,
  type MetricsServer, type MetricsSources,
} from './metrics.js';

const sources: MetricsSources = { version: '1.2.3', dbPath: '/nonexistent/db', webSocketConnections: () => ({ sockets: 3, users: 2 }), gamePlugins: () => ({ starts: 4, crashes: 1 }) };
const TOKEN = 't'.repeat(32);
let server: MetricsServer | undefined;

const start = async (token?: string): Promise<string> => {
  server = await startMetricsServer({ port: 0, host: '127.0.0.1', token }, sources);
  return `http://127.0.0.1:${server.port}`;
};
afterEach(async () => { await server?.close(); server = undefined; });

/** Every sample line must be \`name{labels} number\`, or Prometheus drops the whole scrape. */
function assertExposition(text: string): void {
  for (const line of text.trimEnd().split('\n')) {
    expect(line).toMatch(/^(# (HELP|TYPE) [a-z_]+ .+|[a-z_]+(\{[a-z]+="[^"]*"(,[a-z]+="[^"]*")*\})? -?\d+(\.\d+)?(e[+-]?\d+)?)$/);
  }
}

describe('metrics', () => {
  it('collects nothing while off', async () => {
    recordWsEvent('message_create');
    recordHttpRequest('GET', '/api/health', 200, 5);
    expect(renderMetrics(sources)).toBe('');
    const text = await (await fetch(`${await start()}/metrics`)).text();
    expect(text).not.toContain('veyvox_ws_events_total{');
    expect(text).not.toContain('veyvox_http_request_duration_seconds_count');
  });

  it('keeps every label inside a closed vocabulary', async () => {
    const origin = await start();
    recordWsEvent('message_create');
    recordWsEvent('message_create');
    for (let n = 0; n < 50; n++) recordWsEvent(`made_up_${n}`);
    recordWsEvent({ type: 'object' });
    recordHttpRequest('GET', '/api/channels/:id/messages', 200, 20);
    recordHttpRequest('GET', '/api/channels/:id/messages', 204, 300);
    recordHttpRequest('POST', '/api/channels/:id/messages', 500, 20_000);
    for (let n = 0; n < 50; n++) {
      recordHttpRequest(`M${n}`, undefined, 404, 1);
      recordHttpRequest('GET', `/assets/chunk-${n}.js`, 200, 1);
    }
    recordHttpRequest('GET', '/ws', 101, 3_600_000);
    recordScheduledBackup(true, 1.5);
    recordScheduledBackup(false, 9);

    const response = await fetch(`${origin}/metrics`);
    expect(response.headers.get('content-type')).toContain('version=0.0.4');
    const text = await response.text();
    assertExposition(text);
    const lines = text.split('\n');
    const labelled = (prefix: string) => lines.filter(line => line.startsWith(prefix));
    expect(labelled('veyvox_ws_events_total{')).toEqual([
      'veyvox_ws_events_total{type="message_create"} 2', 'veyvox_ws_events_total{type="other"} 51',
    ]);
    expect(labelled('veyvox_http_request_duration_seconds_count{')).toEqual([
      'veyvox_http_request_duration_seconds_count{method="GET",route="/api/channels/:id/messages",status="2xx"} 2',
      'veyvox_http_request_duration_seconds_count{method="POST",route="/api/channels/:id/messages",status="5xx"} 1',
      'veyvox_http_request_duration_seconds_count{method="OTHER",route="unmatched",status="4xx"} 50',
      'veyvox_http_request_duration_seconds_count{method="GET",route="static",status="2xx"} 50',
    ]);
    const history = 'veyvox_http_request_duration_seconds_bucket{method="GET",route="/api/channels/:id/messages",status="2xx",le=';
    expect(lines).toContain(`${history}"0.025"} 1`);
    expect(lines).toContain(`${history}"0.5"} 2`);
    expect(lines).toContain(`${history}"+Inf"} 2`);
    expect(lines).toContain('veyvox_ws_connections 3');
    expect(lines).toContain('veyvox_game_plugin_crashes_total 1');
    expect(lines).toContain('veyvox_backup_last_success_timestamp_seconds{reason="manual"} 2');
    expect(lines).toContain('veyvox_backup_scheduled_total{result="failure"} 1');
    expect(lines).toContain('veyvox_backup_scheduled_duration_seconds 1.5');
  });

  it('answers nothing without the token, and only /metrics with it', async () => {
    const origin = await start(TOKEN);
    const status = async (path: string, authorization?: string) =>
      (await fetch(`${origin}${path}`, { headers: authorization ? { authorization } : {} })).status;
    expect(await status('/metrics')).toBe(401);
    expect(await status('/', 'Bearer wrong')).toBe(401);
    expect(await status('/metrics', TOKEN)).toBe(401);
    expect(await status('/metrics', `Bearer ${TOKEN}`)).toBe(200);
    expect(await status('/', `Bearer ${TOKEN}`)).toBe(404);
  });

  it('stays off when the port is taken', async () => {
    const holder = http.createServer();
    await new Promise<void>(resolve => { holder.listen(0, '127.0.0.1', resolve); });
    const address = holder.address();
    try {
      await expect(startMetricsServer({ port: typeof address === 'object' && address ? address.port : 0, host: '127.0.0.1', token: undefined }, sources))
        .rejects.toThrow('EADDRINUSE');
      expect(renderMetrics(sources)).toBe('');
    } finally {
      await new Promise(resolve => { holder.close(resolve); });
    }
  });
});
