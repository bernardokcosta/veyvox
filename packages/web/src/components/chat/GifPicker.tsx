import React, { useState, useEffect, useRef, useCallback } from 'react';
import { useTranslation } from 'react-i18next';
import { api } from '../../api/client';
import { getLanguage } from '../../i18n';
import { useSettingsStore } from '../../stores/settingsStore';
import { GIF_PROVIDER_NAMES, fetchGiphyPage, readGifProvider, writeGifProvider } from '../../utils/gifProviders';
import type { GifPage, GifProvider, GifResult } from '@veyvox/shared';

const PAGE_SIZE = 30;

interface GifPickerProps {
  onGifSelect: (url: string) => void;
  /**
   * Mobile rendering: drop the desktop fixed dimensions and let the picker
   * fill its parent (a bottom sheet that controls width + max-height).
   */
  mobile?: boolean;
}

export function GifPicker({ onGifSelect, mobile = false }: GifPickerProps) {
  const { t } = useTranslation(['chat']);
  const providers = useSettingsStore((s) => s.gifProviders);
  const giphyApiKey = useSettingsStore((s) => s.giphyApiKey);
  const [preferred, setPreferred] = useState<GifProvider | null>(readGifProvider);
  // The remembered choice may no longer be configured on this server.
  const provider = preferred && providers.includes(preferred) ? preferred : providers[0] ?? 'klipy';
  const [query, setQuery] = useState('');
  const [debouncedQuery, setDebouncedQuery] = useState('');
  const [results, setResults] = useState<GifResult[]>([]);
  const [loading, setLoading] = useState(true);
  const [failed, setFailed] = useState(false);
  const [nextPos, setNextPos] = useState('');
  const [loadingMore, setLoadingMore] = useState(false);
  const scrollRef = useRef<HTMLDivElement>(null);
  const debounceRef = useRef<ReturnType<typeof setTimeout> | undefined>(undefined);
  /** Bumped on every new listing, so a late page never lands in another provider's grid. */
  const listingRef = useRef(0);

  const fetchPage = useCallback((pos?: string): Promise<GifPage> => {
    const q = debouncedQuery.trim();
    if (provider === 'giphy' && giphyApiKey) {
      return fetchGiphyPage({ apiKey: giphyApiKey, query: q, limit: PAGE_SIZE, pos, language: getLanguage() });
    }
    return q ? api.gif.search(q, PAGE_SIZE, pos) : api.gif.trending(PAGE_SIZE, pos);
  }, [debouncedQuery, provider, giphyApiKey]);

  // Debounce search query
  useEffect(() => {
    if (debounceRef.current) clearTimeout(debounceRef.current);
    debounceRef.current = setTimeout(() => {
      setDebouncedQuery(query);
    }, 300);
    return () => {
      if (debounceRef.current) clearTimeout(debounceRef.current);
    };
  }, [query]);

  // Fetch results when the debounced query or the provider changes
  useEffect(() => {
    listingRef.current += 1;
    const listing = listingRef.current;
    setLoading(true);
    setLoadingMore(false);
    setFailed(false);
    setResults([]);
    setNextPos('');

    const fetchGifs = async () => {
      try {
        const data = await fetchPage();
        if (listing === listingRef.current) {
          setResults(data.results);
          setNextPos(data.next);
          setLoading(false);
        }
      } catch {
        if (listing === listingRef.current) {
          setFailed(true);
          setLoading(false);
        }
      }
    };
    fetchGifs();
    return () => { listingRef.current += 1; };
  }, [fetchPage]);

  // Infinite scroll
  const handleScroll = useCallback(() => {
    const el = scrollRef.current;
    if (!el || loadingMore || !nextPos) return;
    if (el.scrollTop + el.clientHeight >= el.scrollHeight - 100) {
      setLoadingMore(true);
      const listing = listingRef.current;
      const fetchMore = async () => {
        try {
          const data = await fetchPage(nextPos);
          if (listing !== listingRef.current) return;
          setResults((prev) => [...prev, ...data.results]);
          setNextPos(data.next);
        } catch {
          // Keep what is shown and stop paging, so scrolling does not retry a rate-limited provider.
          if (listing === listingRef.current) setNextPos('');
        } finally {
          if (listing === listingRef.current) setLoadingMore(false);
        }
      };
      fetchMore();
    }
  }, [loadingMore, nextPos, fetchPage]);

  const chooseProvider = (next: GifProvider) => {
    setPreferred(next);
    writeGifProvider(next);
    scrollRef.current?.scrollTo?.({ top: 0 });
  };

  // Prevent keyboard events from bubbling
  const handleKeyDown = (e: React.KeyboardEvent) => {
    e.stopPropagation();
  };

  // Mobile: fill parent (sheet sets width + max-height). Desktop: fixed dims
  // matching the legacy popover footprint.
  const rootClass = mobile
    ? 'flex flex-col flex-1 min-h-0 w-full'
    : 'flex flex-col h-[390px] w-[390px]';

  return (
    <div className={rootClass} onKeyDown={handleKeyDown}>
      {/* Search */}
      <div className="px-3 pt-2 pb-1.5 shrink-0">
        <input
          type="text"
          value={query}
          onChange={(e) => setQuery(e.target.value)}
          placeholder={t('chat:gif.searchPlaceholder')}
          className="input-search w-full"
          // Auto-focus only on desktop. On mobile this would force the OS
          // keyboard up the moment the sheet opens, hiding most of the grid.
          autoFocus={!mobile}
        />
        {providers.length > 1 && (
          <div role="group" aria-label={t('chat:gif.provider')} className="flex items-center gap-0.5 pt-1.5">
            {providers.map((name) => (
              <button
                key={name}
                type="button"
                aria-pressed={provider === name}
                onClick={() => chooseProvider(name)}
                className={`px-2.5 py-1 touch:min-h-10 rounded-md text-xs font-medium transition-colors ${
                  provider === name
                    ? 'bg-interactive-selected text-txt-primary'
                    : 'text-txt-tertiary hover:text-txt-secondary hover:bg-interactive-hover'
                }`}
              >
                {GIF_PROVIDER_NAMES[name]}
              </button>
            ))}
          </div>
        )}
      </div>

      {/* Results grid */}
      <div
        ref={scrollRef}
        className="flex-1 overflow-y-auto scrollbar-thin px-2 pb-1"
        onScroll={handleScroll}
      >
        {loading ? (
          <div className="grid grid-cols-2 gap-1.5 p-1">
            {Array.from({ length: 6 }).map((_, i) => (
              <div
                key={i}
                className="bg-surface-elevated rounded-lg animate-pulse"
                style={{ height: 100 + Math.random() * 60 }}
              />
            ))}
          </div>
        ) : failed ? (
          <div className="flex items-center justify-center h-full text-txt-tertiary text-sm text-center px-4">
            {t('chat:gif.loadFailed')}
          </div>
        ) : results.length === 0 ? (
          <div className="flex items-center justify-center h-full text-txt-tertiary text-sm">
            {debouncedQuery.trim() ? t('chat:gif.noResults') : t('chat:gif.noTrending')}
          </div>
        ) : (
          <div className="columns-2 gap-1.5 p-1">
            {results.map((gif, index) => (
              <button
                // A trending list can shift between pages and repeat an id.
                key={`${gif.id}-${index}`}
                onClick={() => onGifSelect(gif.url)}
                className="w-full mb-1.5 rounded-lg overflow-hidden hover:ring-2 hover:ring-accent-primary transition-all break-inside-avoid"
              >
                <img
                  src={gif.previewUrl}
                  alt={gif.title}
                  className="w-full object-cover rounded-lg"
                  loading="lazy"
                  style={{
                    aspectRatio: gif.width && gif.height ? `${gif.width}/${gif.height}` : undefined,
                  }}
                />
              </button>
            ))}
          </div>
        )}
        {loadingMore && (
          <div className="flex justify-center py-2">
            <div className="w-5 h-5 border-2 border-txt-tertiary border-t-transparent rounded-full animate-spin" />
          </div>
        )}
      </div>

      {/* Attribution */}
      <div className="px-3 py-1 text-[10px] text-txt-tertiary text-right shrink-0">
        {provider === 'giphy' ? t('chat:gif.attributionGiphy') : t('chat:gif.attribution')}
      </div>
    </div>
  );
}
