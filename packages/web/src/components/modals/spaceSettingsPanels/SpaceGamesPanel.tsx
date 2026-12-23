import { useCallback, useEffect, useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';
import type { SpaceGameInfo } from '@veyvox/shared/src/games';
import { api } from '../../../api/client';
import { describeError } from '../../../i18n/errors';
import { useAuthStore } from '../../../stores/authStore';
import { Toggle } from '../../ui/Toggle';

function SpaceGameIcon({ iconUrl, name }: { iconUrl: string; name: string }) {
  const [failed, setFailed] = useState(false);

  if (!iconUrl || failed) {
    return (
      <div className="w-10 h-10 rounded-lg bg-accent-primary/15 text-accent-primary flex items-center justify-center flex-shrink-0">
        <svg className="w-5 h-5" fill="none" viewBox="0 0 24 24" stroke="currentColor" strokeWidth={1.75} aria-hidden="true">
          <path
            strokeLinecap="round"
            strokeLinejoin="round"
            d="M14.25 6.087c0-.355.186-.676.401-.959.221-.29.349-.634.349-1.003 0-1.036-1.007-1.875-2.25-1.875s-2.25.84-2.25 1.875c0 .369.128.713.349 1.003.215.283.401.604.401.959v0a.64.64 0 01-.657.643 48.39 48.39 0 01-4.163-.3c.186 1.613.293 3.25.315 4.907a.656.656 0 01-.658.663v0c-.355 0-.676-.186-.959-.401a1.647 1.647 0 00-1.003-.349c-1.036 0-1.875 1.007-1.875 2.25s.84 2.25 1.875 2.25c.369 0 .713-.128 1.003-.349.283-.215.604-.401.959-.401v0c.31 0 .555.26.532.57a48.039 48.039 0 01-.642 5.056c1.518.19 3.058.309 4.616.354a.64.64 0 00.657-.643v0c0-.355-.186-.676-.401-.959a1.647 1.647 0 01-.349-1.003c0-1.035 1.008-1.875 2.25-1.875 1.243 0 2.25.84 2.25 1.875 0 .369-.128.713-.349 1.003-.215.283-.4.604-.4.959v0c0 .333.277.599.61.58a48.1 48.1 0 005.427-.63 48.05 48.05 0 00.582-4.717.532.532 0 00-.533-.57v0c-.355 0-.676.186-.959.401-.29.221-.634.349-1.003.349-1.035 0-1.875-1.007-1.875-2.25s.84-2.25 1.875-2.25c.37 0 .713.128 1.003.349.283.215.604.401.96.401v0a.656.656 0 00.658-.663 48.422 48.422 0 00-.37-5.36c-1.886.342-3.81.574-5.766.689a.578.578 0 01-.61-.58v0z"
          />
        </svg>
      </div>
    );
  }

  return (
    <img
      src={iconUrl}
      alt={name}
      onError={() => setFailed(true)}
      className="w-10 h-10 rounded-lg object-cover bg-tint/[0.04] flex-shrink-0"
    />
  );
}

function formatVersionTag(version: string): string {
  return `v${version}`;
}

export function SpaceGamesPanel({ spaceId }: { spaceId: string }) {
  const revision = useAuthStore((s) => s.sessionRevision);
  return <SpaceGamesPanelContent key={`${revision}:${spaceId}`} spaceId={spaceId} revision={revision} />;
}

function SpaceGamesPanelContent({ spaceId, revision }: { spaceId: string; revision: number }) {
  const { t } = useTranslation(['spaces', 'common']);
  const [games, setGames] = useState<SpaceGameInfo[]>([]);
  const [loading, setLoading] = useState(true);
  const [loadError, setLoadError] = useState('');
  const [actionError, setActionError] = useState('');
  const [savingIds, setSavingIds] = useState<Set<string>>(() => new Set());

  const alive = useRef(true);
  useEffect(() => {
    alive.current = true;
    return () => {
      alive.current = false;
    };
  }, []);

  const isCurrent = useCallback(
    () => alive.current && revision === useAuthStore.getState().sessionRevision,
    [revision],
  );

  const loadGames = useCallback(async () => {
    setLoading(true);
    setLoadError('');
    try {
      const { games: list } = await api.spaceGames.list(spaceId);
      if (!isCurrent()) return;
      setGames(list);
    } catch (err) {
      if (isCurrent()) setLoadError(describeError(err) || t('spaces:settings.games.loadFailed'));
    } finally {
      if (isCurrent()) setLoading(false);
    }
  }, [spaceId, isCurrent, t]);

  useEffect(() => {
    void loadGames();
  }, [loadGames]);

  const handleToggle = async (game: SpaceGameInfo, enabled: boolean) => {
    setActionError('');
    setSavingIds((prev) => new Set(prev).add(game.id));
    try {
      const { game: updated } = await api.spaceGames.setEnabled(spaceId, game.id, enabled);
      if (!isCurrent()) return;
      setGames((prev) => prev.map((item) => (item.id === updated.id ? updated : item)));
    } catch (err) {
      if (isCurrent()) setActionError(describeError(err));
    } finally {
      if (isCurrent()) {
        setSavingIds((prev) => {
          const next = new Set(prev);
          next.delete(game.id);
          return next;
        });
      }
    }
  };

  return (
    <section className="space-y-5">
      <div>
        <h2 className="text-lg font-semibold text-txt-primary">{t('spaces:settings.games.title')}</h2>
        <p className="text-xs text-txt-tertiary mt-1">{t('spaces:settings.games.description')}</p>
      </div>

      {actionError && (
        <div
          role="alert"
          className="rounded-lg bg-accent-rose/10 border border-accent-rose/25 px-3 py-2 text-xs text-txt-danger"
        >
          {actionError}
        </div>
      )}

      {loading ? (
        <div className="text-sm text-txt-tertiary">{t('common:states.loading')}</div>
      ) : loadError ? (
        <div className="space-y-3">
          <div
            role="alert"
            className="rounded-lg bg-accent-rose/10 border border-accent-rose/25 p-3 text-sm text-txt-danger"
          >
            {loadError}
          </div>
          <button
            type="button"
            onClick={() => void loadGames()}
            className="px-3 py-1.5 touch:min-h-10 text-sm text-txt-secondary hover:text-txt-primary bg-tint/[0.04] hover:bg-tint/[0.08] rounded-lg transition-colors"
          >
            {t('common:actions.tryAgain')}
          </button>
        </div>
      ) : games.length === 0 ? (
        <div className="rounded-xl bg-tint/[0.02] border border-tint/[0.05] p-6 text-center space-y-1">
          <div className="text-sm font-medium text-txt-secondary">{t('spaces:settings.games.empty')}</div>
          <p className="text-xs text-txt-tertiary">{t('spaces:settings.games.emptyHint')}</p>
        </div>
      ) : (
        <div className="space-y-3">
          {games.map((game) => {
            const isSaving = savingIds.has(game.id);
            const isUnavailable = game.status !== 'installed';
            return (
              <div
                key={game.id}
                className="rounded-xl bg-tint/[0.025] border border-tint/[0.06] p-4 flex items-start gap-3.5"
              >
                <SpaceGameIcon iconUrl={game.iconUrl} name={game.name} />
                <div className="flex-1 min-w-0">
                  <div className="flex flex-wrap items-center gap-2">
                    <span className="text-sm font-semibold text-txt-primary truncate">{game.name}</span>
                    <span className="glass-pill px-2 py-0.5 rounded-full text-[11px] font-medium text-txt-secondary">
                      {formatVersionTag(game.version)}
                    </span>
                    {isUnavailable && (
                      <span className="px-2 py-0.5 rounded-full text-[11px] font-medium bg-accent-amber/15 text-accent-amber">
                        {t('spaces:settings.games.unavailable')}
                      </span>
                    )}
                  </div>
                  {game.description && (
                    <p className="text-xs text-txt-secondary mt-1">{game.description}</p>
                  )}
                  <div className="text-[11px] text-txt-tertiary mt-1.5">
                    {t('spaces:settings.games.playersRange', {
                      min: game.minPlayers,
                      max: game.maxPlayers,
                    })}
                  </div>
                </div>
                <div className="pt-0.5 flex-shrink-0">
                  <Toggle
                    enabled={game.enabled}
                    onChange={(enabled) => void handleToggle(game, enabled)}
                    disabled={isSaving}
                    ariaLabel={t('spaces:settings.games.toggleAria', { name: game.name })}
                  />
                </div>
              </div>
            );
          })}
        </div>
      )}
    </section>
  );
}
