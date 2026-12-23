import { afterAll, beforeAll, describe, expect, it } from 'vitest';
import crypto from 'node:crypto';
import { createServer } from 'node:net';
import { bootInstance } from './helpers/instanceHarness.js';
import { registerLocal } from './helpers/testUsers.js';
import { connectWs } from './helpers/wsListener.js';

const token = crypto.randomBytes(32).toString('hex');
let booted: Awaited<ReturnType<typeof bootInstance>>;
let metricsPort: number;

beforeAll(async () => {
  metricsPort = await new Promise<number>((resolve, reject) => {
    const probe = createServer().once('error', reject).listen(0, '127.0.0.1', () => {
      const address = probe.address();
      probe.close(() => resolve(typeof address === 'object' && address ? address.port : 0));
    });
  });
  booted = await bootInstance({ environment: { METRICS_PORT: String(metricsPort), METRICS_TOKEN: token } });
}, 90_000);
afterAll(async () => { await booted?.cleanup(); });

describe('metrics listener of a running server', () => {
  it('reports real traffic on its own port only, without ids or names', async () => {
    const { instance } = booted;
    const user = await registerLocal(instance, 'metrics');
    const socket = await connectWs(instance.origin, user.token);
    try {
      socket.send({ type: 'ping' });
      await socket.waitForEvent('pong');
      await fetch(`${instance.origin}/api/users/${user.id}`, { headers: { authorization: `Bearer ${user.token}` } });

      const response = await fetch(`http://127.0.0.1:${metricsPort}/metrics`, { headers: { authorization: `Bearer ${token}` } });
      expect(response.status).toBe(200);
      const text = await response.text();
      expect(text).toContain('veyvox_ws_connections 1\n');
      expect(text).toContain('veyvox_ws_events_total{type="ping"} 1\n');
      expect(text).toContain('veyvox_http_request_duration_seconds_count{method="POST",route="/api/auth/register",status="2xx"} 1\n');
      expect(text).toMatch(/^veyvox_db_size_bytes [1-9]\d+$/m);
      expect(text).not.toContain(user.id);
      expect(text).not.toContain(user.username);

      // The app port answers with its web client or a 404, never with metrics.
      const onAppPort = await fetch(`${instance.origin}/metrics`, { headers: { authorization: `Bearer ${token}` } });
      expect(await onAppPort.text()).not.toContain('veyvox_ws_connections');
      expect((await fetch(`http://127.0.0.1:${metricsPort}/metrics`)).status).toBe(401);
    } finally { socket.close(); }
  }, 30_000);
});
