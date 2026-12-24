import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { fetchGiphyPage } from './gifProviders';

const PREVIEW = 'https://media1.giphy.com/media/v1.abc/a/200w.webp?cid=1&rid=200w.webp&ct=g';
const FULL = 'https://media1.giphy.com/media/v1.abc/a/giphy.webp?cid=1&rid=giphy.webp&ct=g';
const gif = {
  id: 'a', title: 'Cat',
  images: { original: { webp: FULL, width: '480', height: '270' }, fixed_width: { webp: PREVIEW, width: '200', height: '113' } },
};
const fetchMock = vi.fn();
const answer = (body: unknown, status = 200) => fetchMock.mockResolvedValue(new Response(JSON.stringify(body), { status }));
const calledUrl = () => new URL(String(fetchMock.mock.calls[0]?.[0]));
const base = { apiKey: 'key', query: '', limit: 30, language: 'en' } as const;

beforeEach(() => { fetchMock.mockReset(); vi.stubGlobal('fetch', fetchMock); });
afterEach(() => { vi.unstubAllGlobals(); });

describe('fetchGiphyPage', () => {
  it('asks GIPHY for trending and keeps its media URLs untouched', async () => {
    answer({ data: [gif], pagination: { offset: 0, count: 1, total_count: 1 } });
    await expect(fetchGiphyPage(base)).resolves.toEqual({
      results: [{ id: 'a', title: 'Cat', previewUrl: PREVIEW, url: FULL, width: 200, height: 113 }],
      next: '',
    });
    const url = calledUrl();
    expect(url.origin + url.pathname).toBe('https://api.giphy.com/v1/gifs/trending');
    expect(Object.fromEntries(url.searchParams)).toMatchObject({ api_key: 'key', limit: '30', offset: '0', rating: 'pg-13' });
    expect(url.searchParams.has('q')).toBe(false);
  });

  it('searches in the interface language, from the cursor, within the query limit', async () => {
    answer({ data: [gif], pagination: { offset: 30, count: 30, total_count: 500 } });
    const page = await fetchGiphyPage({ ...base, query: 'x'.repeat(80), pos: '30', language: 'zh' });
    expect(page.next).toBe('60');
    const url = calledUrl();
    expect(url.pathname).toBe('/v1/gifs/search');
    expect(url.searchParams.get('q')).toHaveLength(50);
    expect(url.searchParams.get('offset')).toBe('30');
    expect(url.searchParams.get('lang')).toBe('zh-CN');
  });

  it('stops at the last offset GIPHY accepts', async () => {
    answer({ data: [gif], pagination: { offset: 480, count: 30, total_count: 5000 } });
    expect((await fetchGiphyPage({ ...base, pos: '480' })).next).toBe('');
  });

  it('skips an entry without the renditions it needs', async () => {
    answer({ data: [{ id: 'b', images: {} }, gif], pagination: { offset: 0, count: 2, total_count: 2 } });
    expect((await fetchGiphyPage(base)).results.map((r) => r.id)).toEqual(['a']);
  });

  it('throws when the key is refused or rate limited, and on an empty 200', async () => {
    answer({ meta: { status: 429 } }, 429);
    await expect(fetchGiphyPage(base)).rejects.toThrow('429');
    answer({});
    await expect(fetchGiphyPage(base)).rejects.toThrow('no data');
  });
});
