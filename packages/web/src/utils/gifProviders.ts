import type { GifPage, GifProvider, GifResult } from '@veyvox/shared';
import type { SupportedLanguage } from '../i18n/languages';

/** Brand names, the same in every language. */
export const GIF_PROVIDER_NAMES: Record<GifProvider, string> = { klipy: 'Klipy', giphy: 'GIPHY' };

const STORAGE_KEY = 'veyvox-gif-provider';

/** The provider last used on this device, or null when none was chosen. */
export function readGifProvider(): GifProvider | null {
  try {
    const stored = localStorage.getItem(STORAGE_KEY);
    return stored === 'klipy' || stored === 'giphy' ? stored : null;
  } catch {
    return null;
  }
}

export function writeGifProvider(provider: GifProvider): void {
  try { localStorage.setItem(STORAGE_KEY, provider); } catch { /* Applied while the picker is open. */ }
}

const GIPHY_API = 'https://api.giphy.com/v1/gifs';
/** GIPHY answers 414 past this. */
const GIPHY_QUERY_MAX = 50;
const GIPHY_MAX_OFFSET = { search: 4999, trending: 499 };
const GIPHY_RATING = 'pg-13';

interface GiphyRendition {
  url?: string;
  webp?: string;
  width?: string;
  height?: string;
}

interface GiphyGif {
  id: string;
  title?: string;
  images?: {
    original?: GiphyRendition;
    downsized_medium?: GiphyRendition;
    fixed_width?: GiphyRendition;
  };
}

interface GiphyResponse {
  data?: GiphyGif[];
  pagination?: { offset: number; count: number; total_count?: number };
}

/** GIPHY's code for the interface language, where it differs from ours. */
function giphyLanguage(language: SupportedLanguage): string {
  if (language === 'zh') return 'zh-CN';
  if (language === 'nb') return 'no';
  return language;
}

function toGifResult(gif: GiphyGif): GifResult | null {
  const preview = gif.images?.fixed_width;
  // The URLs must be used exactly as returned, query string included.
  const previewUrl = preview?.webp || preview?.url;
  const url = gif.images?.original?.webp || gif.images?.downsized_medium?.url || gif.images?.original?.url;
  if (!previewUrl || !url) return null;
  return {
    id: gif.id,
    title: gif.title ?? '',
    previewUrl,
    url,
    width: Number(preview?.width) || 0,
    height: Number(preview?.height) || 0,
  };
}

/**
 * Fetches one page from GIPHY: a search, or what is trending when the query is empty.
 *
 * This runs in the client on purpose. GIPHY forbids proxying or caching its API
 * and requires each call to come from the member's own app.
 * Throws when GIPHY refuses the call, so the picker can tell that from no results.
 */
export async function fetchGiphyPage({ apiKey, query, limit, pos, language }: {
  apiKey: string;
  query: string;
  limit: number;
  pos?: string;
  language: SupportedLanguage;
}): Promise<GifPage> {
  const endpoint = query ? 'search' : 'trending';
  const params = new URLSearchParams({
    api_key: apiKey,
    limit: String(limit),
    offset: String(Number(pos) || 0),
    rating: GIPHY_RATING,
    bundle: 'messaging_non_clips',
  });
  if (query) {
    params.set('q', query.slice(0, GIPHY_QUERY_MAX));
    params.set('lang', giphyLanguage(language));
  }

  const response = await fetch(`${GIPHY_API}/${endpoint}?${params}`);
  if (!response.ok) throw new Error(`GIPHY ${endpoint} failed: HTTP ${response.status}`);
  const body = (await response.json()) as GiphyResponse;
  // During an outage GIPHY can answer 200 with nothing in it.
  if (!body.data || !body.pagination) throw new Error(`GIPHY ${endpoint} returned no data`);

  const { offset, count, total_count: total } = body.pagination;
  const nextOffset = offset + count;
  const hasNext = count > 0
    && nextOffset <= GIPHY_MAX_OFFSET[endpoint]
    && (total === undefined ? count >= limit : nextOffset < total);
  return {
    results: body.data.map(toGifResult).filter((gif): gif is GifResult => gif !== null),
    next: hasNext ? String(nextOffset) : '',
  };
}
