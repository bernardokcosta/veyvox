import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

const STRONG = 'x'.repeat(32);

async function load(env: Record<string, string>) {
  for (const [key, value] of Object.entries(env)) vi.stubEnv(key, value);
  vi.resetModules();
  return (await import('./config.js')).config.metrics;
}

beforeEach(() => { for (const key of ['METRICS_PORT', 'METRICS_HOST', 'METRICS_TOKEN']) vi.stubEnv(key, undefined); });
afterEach(() => { vi.unstubAllEnvs(); });

describe('metrics configuration', () => {
  it('is off unless a port is set, whatever else is', async () => {
    expect(await load({})).toBeNull();
    expect(await load({ METRICS_PORT: '' })).toBeNull();
    expect(await load({ METRICS_HOST: '0.0.0.0' })).toBeNull();
  });

  it('stays on this machine by default and accepts a real token elsewhere', async () => {
    expect(await load({ METRICS_PORT: '9464' })).toEqual({ port: 9464, host: '127.0.0.1', token: undefined });
    expect(await load({ METRICS_PORT: '9464', METRICS_HOST: '0.0.0.0', METRICS_TOKEN: STRONG }))
      .toEqual({ port: 9464, host: '0.0.0.0', token: STRONG });
  });

  it.each<Record<string, string>>([
    { METRICS_HOST: '0.0.0.0' },
    { METRICS_HOST: '::' },
    { METRICS_HOST: '192.0.2.10', METRICS_TOKEN: 'short' },
    { METRICS_HOST: '127.0.0.1.example.com' },
    { METRICS_HOST: '0.0.0.0', METRICS_TOKEN: ' '.repeat(40) },
  ])('refuses to boot when other machines could read it: %o', async env => {
    await expect(load({ METRICS_PORT: '9464', ...env })).rejects.toThrow('METRICS_TOKEN');
  });

  it('refuses the app port and anything that is not a port', async () => {
    await expect(load({ METRICS_PORT: '3000', PORT: '3000' })).rejects.toThrow('must differ from PORT');
    await expect(load({ METRICS_PORT: '70000' })).rejects.toThrow('METRICS_PORT');
    await expect(load({ METRICS_PORT: 'yes' })).rejects.toThrow('METRICS_PORT');
  });
});
