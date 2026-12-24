import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import Fastify, { type FastifyInstance } from 'fastify';

const state = vi.hoisted(() => ({ row: undefined as Record<string, unknown> | undefined }));
vi.mock('../db/index.js', async () => {
  const schema = await vi.importActual<typeof import('../db/schema.js')>('../db/schema.js');
  return { schema, getDb: () => ({ select: () => ({ from: () => ({ where: () => ({ get: () => state.row }) }) }) }) };
});
vi.mock('../utils/auth.js', () => ({ authenticate: async () => {} }));

import { gifRoutes } from './gif.js';

let app: FastifyInstance;
beforeEach(async () => { state.row = undefined; app = Fastify(); await app.register(gifRoutes); });
afterEach(async () => { vi.unstubAllGlobals(); await app.close(); });

describe('GET /api/gif/enabled', () => {
  it.each([
    [undefined, { enabled: false, klipy: false, giphyApiKey: null }],
    [{ gifApiKey: 'klipy-key', giphyApiKey: null }, { enabled: true, klipy: true, giphyApiKey: null }],
    [{ gifApiKey: null, giphyApiKey: 'giphy-key' }, { enabled: true, klipy: false, giphyApiKey: 'giphy-key' }],
    [{ gifApiKey: 'klipy-key', giphyApiKey: 'giphy-key' }, { enabled: true, klipy: true, giphyApiKey: 'giphy-key' }],
    [{ gifApiKey: '', giphyApiKey: '' }, { enabled: false, klipy: false, giphyApiKey: null }],
  ])('reports the configured providers for %j without the Klipy key', async (row, expected) => {
    state.row = row;
    const res = await app.inject('/api/gif/enabled');
    expect(res.json()).toEqual(expected);
    expect(res.body).not.toContain('klipy-key');
    expect(res.headers['cache-control']).toBe('no-store');
  });
});

describe('Klipy routes', () => {
  it('make no outside request when only GIPHY is configured', async () => {
    const fetchMock = vi.fn();
    vi.stubGlobal('fetch', fetchMock);
    state.row = { gifApiKey: null, giphyApiKey: 'giphy-key' };
    for (const url of ['/api/gif/trending', '/api/gif/search?q=cat']) {
      expect((await app.inject(url)).json()).toEqual({ results: [], next: '' });
    }
    expect(fetchMock).not.toHaveBeenCalled();
  });
});
