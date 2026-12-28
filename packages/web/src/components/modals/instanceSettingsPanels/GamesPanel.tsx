import { useCallback, useEffect, useRef, useState, type FormEvent } from 'react';
import { useTranslation } from 'react-i18next';
import type {
  GameInstallPreview,
  GamePluginPermission,
  InstalledGameInfo,
  InstalledGameStatus,
  OptionalGameDecisions,
} from '@veyvox/shared/src/games';
import { api, type GameSettingsChange } from '../../../api/client';
import { describeError } from '../../../i18n/errors';
import { useAuthStore } from '../../../stores/authStore';
import { useUIStore } from '../../../stores/uiStore';
import { ConfirmDialog } from '../../ui/ConfirmDialog';
import { LoadingSpinner } from '../../ui/LoadingSpinner';
import { Toggle } from '../../ui/Toggle';

function GameIcon({ gameId, version, name, hasIcon }: { gameId: string; version: string; name: string; hasIcon: boolean }) {
  const [failed, setFailed] = useState(false);

  if (!hasIcon || failed) {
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
      src={`/api/games/${encodeURIComponent(gameId)}/icon?v=${encodeURIComponent(version)}`}
      alt={name}
      onError={() => setFailed(true)}
      className="w-10 h-10 rounded-lg object-cover bg-tint/[0.04] flex-shrink-0"
    />
  );
}

function statusPillClasses(status: InstalledGameStatus): string {
  switch (status) {
    case 'installed':
      return 'bg-status-online/15 text-status-online';
    case 'installing':
      return 'bg-accent-amber/15 text-accent-amber';
    case 'error':
      return 'bg-accent-rose/15 text-accent-rose';
  }
}

const PERMISSION_LABELS = {
  'voice.presence': 'admin:games.permissions.voicePresence',
  'profiles.read': 'admin:games.permissions.profilesRead',
  'ranking.read': 'admin:games.permissions.rankingRead',
  'ranking.write': 'admin:games.permissions.rankingWrite',
  'realtime.data': 'admin:games.permissions.realtimeData',
} as const satisfies Record<GamePluginPermission, string>;

function PermissionList({ permissions }: { permissions: GamePluginPermission[] }) {
  const { t } = useTranslation(['admin']);
  return (
    <ul className="list-disc ps-5 space-y-0.5">
      {permissions.map((permission) => (
        <li key={permission}>{t(PERMISSION_LABELS[permission])}</li>
      ))}
    </ul>
  );
}

/** Whether players may be connected to each other, and what that means for them. */
function DirectSwitch({ name, isAllowed, isUndecided = false, disabled, onChange }: {
  name: string;
  isAllowed: boolean;
  isUndecided?: boolean;
  disabled: boolean;
  onChange: (isAllowed: boolean) => void;
}) {
  const { t } = useTranslation(['admin']);
  return (
    <div className="flex items-center justify-between gap-3">
      <div className="min-w-0">
        <div className="text-xs text-txt-secondary">{t('admin:games.direct.label')}</div>
        <div className="text-[11px] text-txt-tertiary mt-0.5">{t('admin:games.direct.hint')}</div>
        {isUndecided && (
          <div className="text-[11px] text-accent-amber mt-0.5">{t('admin:games.direct.undecided')}</div>
        )}
      </div>
      <Toggle
        enabled={isAllowed}
        onChange={onChange}
        disabled={disabled}
        ariaLabel={t('admin:games.direct.aria', { name })}
      />
    </div>
  );
}

function formatVersionTag(version: string): string {
  return `v${version}`;
}

function isValidHttpUrl(value: string): boolean {
  try {
    const parsed = new URL(value);
    return parsed.protocol === 'http:' || parsed.protocol === 'https:';
  } catch {
    return false;
  }
}

export function GamesPanel() {
  const revision = useAuthStore((s) => s.sessionRevision);
  return <GamesPanelContent key={revision} revision={revision} />;
}

function GamesPanelContent({ revision }: { revision: number }) {
  const { t } = useTranslation(['admin', 'common']);
  const addToast = useUIStore((s) => s.addToast);

  const [games, setGames] = useState<InstalledGameInfo[]>([]);
  const [loading, setLoading] = useState(true);
  const [loadError, setLoadError] = useState('');

  const [manifestUrl, setManifestUrl] = useState('');
  const [installing, setInstalling] = useState(false);
  const [installError, setInstallError] = useState('');
  const [checking, setChecking] = useState(false);
  const [toConfirm, setToConfirm] = useState<{ manifestUrl: string; preview: GameInstallPreview } | null>(null);

  const [isDirectAllowed, setIsDirectAllowed] = useState(false);

  const [updatingIds, setUpdatingIds] = useState<Set<string>>(() => new Set());
  const [savingSettingsIds, setSavingSettingsIds] = useState<Set<string>>(() => new Set());
  const [actionError, setActionError] = useState('');

  const [removeTarget, setRemoveTarget] = useState<InstalledGameInfo | null>(null);
  const [removing, setRemoving] = useState(false);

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
      const { games: list } = await api.adminGames.list();
      if (!isCurrent()) return;
      setGames(list);
    } catch (err) {
      if (isCurrent()) setLoadError(describeError(err) || t('admin:games.list.loadFailed'));
    } finally {
      if (isCurrent()) setLoading(false);
    }
  }, [isCurrent, t]);

  useEffect(() => {
    void loadGames();
  }, [loadGames]);

  const upsertGame = (updated: InstalledGameInfo) => {
    setGames((prev) => {
      const idx = prev.findIndex((g) => g.id === updated.id);
      if (idx === -1) return [...prev, updated];
      const next = [...prev];
      next[idx] = updated;
      return next;
    });
  };

  const handleReview = async (e: FormEvent) => {
    e.preventDefault();
    const trimmed = manifestUrl.trim();
    if (!isValidHttpUrl(trimmed)) {
      setInstallError(t('admin:games.add.invalidUrl'));
      return;
    }

    setChecking(true);
    setInstallError('');
    try {
      const { preview } = await api.adminGames.preview(trimmed);
      if (isCurrent()) {
        setIsDirectAllowed(false);
        setToConfirm({ manifestUrl: trimmed, preview });
      }
    } catch (err) {
      if (isCurrent()) setInstallError(describeError(err));
    } finally {
      if (isCurrent()) setChecking(false);
    }
  };

  const handleInstall = async () => {
    if (!toConfirm) return;
    const decisions: OptionalGameDecisions = toConfirm.preview.optionalPermissions.includes('realtime.direct')
      ? { 'realtime.direct': isDirectAllowed }
      : {};
    setInstalling(true);
    try {
      const { game } = await api.adminGames.install(toConfirm.manifestUrl, toConfirm.preview.manifestHash, decisions);
      if (!isCurrent()) return;
      upsertGame(game);
      setManifestUrl('');
      addToast(t('admin:games.add.installedToast', { name: game.name }), 'success', 3000);
    } catch (err) {
      if (isCurrent()) setInstallError(describeError(err));
    } finally {
      if (isCurrent()) {
        setInstalling(false);
        setToConfirm(null);
      }
    }
  };

  const handleToggleSetting = async (
    game: InstalledGameInfo,
    patch: GameSettingsChange,
  ) => {
    setActionError('');
    setSavingSettingsIds((prev) => new Set(prev).add(game.id));
    try {
      const { game: updated } = await api.adminGames.updateSettings(game.id, patch);
      if (!isCurrent()) return;
      upsertGame(updated);
    } catch (err) {
      if (isCurrent()) setActionError(describeError(err));
    } finally {
      if (isCurrent()) {
        setSavingSettingsIds((prev) => {
          const next = new Set(prev);
          next.delete(game.id);
          return next;
        });
      }
    }
  };

  const changeVersion = async (
    game: InstalledGameInfo,
    request: () => Promise<{ game: InstalledGameInfo }>,
    onChanged: (updated: InstalledGameInfo) => void,
  ) => {
    setActionError('');
    setUpdatingIds((prev) => new Set(prev).add(game.id));
    try {
      const { game: updated } = await request();
      if (!isCurrent()) return;
      upsertGame(updated);
      onChanged(updated);
    } catch (err) {
      if (isCurrent()) setActionError(describeError(err));
    } finally {
      if (isCurrent()) {
        setUpdatingIds((prev) => {
          const next = new Set(prev);
          next.delete(game.id);
          return next;
        });
      }
    }
  };

  const handleUpdate = (game: InstalledGameInfo, approved?: GamePluginPermission[]) =>
    changeVersion(
      game,
      () => api.adminGames.update(game.id, approved),
      (updated) => {
        // The card now shows what the new version asks for.
        if (updated.pendingUpdate) return;
        const values = { name: updated.name, version: updated.version };
        if (updated.version !== game.version) {
          addToast(t('admin:games.actions.updatedToast', values), 'success', 3000);
        } else {
          addToast(t('admin:games.actions.upToDateToast', values), 'info', 3000);
        }
      },
    );

  const handleRollback = (game: InstalledGameInfo) =>
    changeVersion(
      game,
      () => api.adminGames.rollback(game.id),
      (updated) =>
        addToast(
          t('admin:games.actions.rolledBackToast', { name: updated.name, version: updated.version }),
          'success',
          5000,
        ),
    );

  const handleConfirmRemove = async () => {
    if (!removeTarget) return;
    const target = removeTarget;
    setRemoving(true);
    setActionError('');
    try {
      await api.adminGames.remove(target.id);
      if (!isCurrent()) return;
      setGames((prev) => prev.filter((g) => g.id !== target.id));
      setRemoveTarget(null);
      addToast(t('admin:games.actions.removedToast', { name: target.name }), 'success', 3000);
    } catch (err) {
      if (isCurrent()) {
        setActionError(describeError(err));
        setRemoveTarget(null);
      }
    } finally {
      if (isCurrent()) setRemoving(false);
    }
  };

  return (
    <div className="space-y-5">
      <div>
        <h2 className="text-lg font-semibold text-txt-primary">{t('admin:games.title')}</h2>
        <p className="text-xs text-txt-tertiary mt-1">{t('admin:games.description')}</p>
      </div>

      {/* Add game card */}
      <form
        onSubmit={(e) => void handleReview(e)}
        className="rounded-xl bg-tint/[0.025] border border-tint/[0.06] p-4 space-y-3"
      >
        <div className="text-sm font-medium text-txt-primary">{t('admin:games.add.title')}</div>

        <div className="space-y-1.5">
          <label
            htmlFor="game-manifest-url"
            className="block text-[11px] font-semibold text-txt-tertiary uppercase tracking-wider"
          >
            {t('admin:games.add.manifestLabel')}
          </label>
          <div className="flex flex-wrap gap-2">
            <input
              id="game-manifest-url"
              type="url"
              value={manifestUrl}
              onChange={(e) => {
                setManifestUrl(e.target.value);
                if (installError) setInstallError('');
              }}
              placeholder={t('admin:games.add.manifestPlaceholder')}
              disabled={checking || installing}
              className="input-standard flex-1 min-w-0"
            />
            <button
              type="submit"
              disabled={checking || installing || manifestUrl.trim().length === 0}
              className="inline-flex items-center justify-center gap-2 px-4 py-2 touch:min-h-10 rounded-lg bg-accent-primary hover:bg-accent-primary-hover text-white text-sm font-medium transition-colors disabled:opacity-50 shrink-0"
            >
              {(checking || installing) && <LoadingSpinner size={14} />}
              <span>{installing ? t('admin:games.add.installing') : t('admin:games.add.submit')}</span>
            </button>
          </div>
        </div>

        {installError && (
          <div
            role="alert"
            className="rounded-lg bg-accent-rose/10 border border-accent-rose/25 px-3 py-2 text-xs text-txt-danger"
          >
            {installError}
          </div>
        )}

        <div className="rounded-lg bg-accent-amber/10 border border-accent-amber/20 px-3 py-2 text-xs text-txt-secondary flex items-start gap-2">
          <svg
            className="w-4 h-4 text-accent-amber flex-shrink-0 mt-0.5"
            fill="none"
            viewBox="0 0 24 24"
            stroke="currentColor"
            strokeWidth={1.75}
            aria-hidden="true"
          >
            <path
              strokeLinecap="round"
              strokeLinejoin="round"
              d="M12 9v3.75m-9.303 3.376c-.866 1.5.217 3.374 1.948 3.374h14.71c1.73 0 2.813-1.874 1.948-3.374L13.949 3.378c-.866-1.5-3.032-1.5-3.898 0L2.697 16.126zM12 15.75h.007v.008H12v-.008z"
            />
          </svg>
          <span>{t('admin:games.add.trustNotice')}</span>
        </div>
      </form>

      {actionError && (
        <div
          role="alert"
          className="rounded-lg bg-accent-rose/10 border border-accent-rose/25 px-3 py-2 text-xs text-txt-danger"
        >
          {actionError}
        </div>
      )}

      {/* Installed games list */}
      <div className="space-y-2.5">
        <div className="text-[11px] font-semibold text-txt-tertiary uppercase tracking-wider">
          {t('admin:games.list.heading')}
        </div>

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
            <div className="text-sm font-medium text-txt-secondary">{t('admin:games.list.empty')}</div>
            <p className="text-xs text-txt-tertiary">{t('admin:games.list.emptyHint')}</p>
          </div>
        ) : (
          <div className="space-y-3">
            {games.map((game) => {
              const isUpdating = updatingIds.has(game.id);
              const isSavingSettings = savingSettingsIds.has(game.id);
              return (
                <div
                  key={game.id}
                  className="rounded-xl bg-tint/[0.025] border border-tint/[0.06] p-4 space-y-3"
                >
                  <div className="flex items-start gap-3">
                    <GameIcon gameId={game.id} version={game.version} name={game.name} hasIcon={game.hasIcon} />
                    <div className="flex-1 min-w-0">
                      <div className="flex flex-wrap items-center gap-2">
                        <span className="text-sm font-semibold text-txt-primary truncate">{game.name}</span>
                        <span className="glass-pill px-2 py-0.5 rounded-full text-[11px] font-medium text-txt-secondary">
                          {formatVersionTag(game.version)}
                        </span>
                        <span
                          className={`px-2 py-0.5 rounded-full text-[11px] font-medium ${game.disabled ? 'bg-tint/[0.06] text-txt-tertiary' : statusPillClasses(game.status)}`}
                        >
                          {t(`admin:games.status.${game.disabled ? 'disabled' : game.status}`)}
                        </span>
                      </div>
                      <div className="flex flex-wrap items-center gap-x-2 gap-y-0.5 text-xs text-txt-tertiary mt-0.5">
                        <span>{t('admin:games.list.byAuthor', { author: game.author })}</span>
                        <span aria-hidden="true">·</span>
                        <span>
                          {t('admin:games.list.playersRange', {
                            min: game.minPlayers,
                            max: game.maxPlayers,
                          })}
                        </span>
                      </div>
                      {game.description && (
                        <p className="text-xs text-txt-secondary mt-1.5">{game.description}</p>
                      )}
                      <div
                        className="text-[11px] font-mono text-txt-tertiary truncate mt-1.5"
                        title={game.manifestUrl}
                      >
                        {game.manifestUrl}
                      </div>
                    </div>

                    <div className="flex items-center gap-1.5 flex-shrink-0">
                      <button
                        type="button"
                        onClick={() => void handleUpdate(game)}
                        disabled={isUpdating || removing}
                        className="inline-flex items-center gap-1.5 px-2.5 py-1.5 touch:min-h-10 rounded-lg text-xs font-medium text-txt-secondary hover:text-txt-primary bg-tint/[0.04] hover:bg-tint/[0.08] transition-colors disabled:opacity-50"
                      >
                        {isUpdating && <LoadingSpinner size={12} />}
                        <span>{isUpdating ? t('admin:games.actions.updating') : t('admin:games.actions.update')}</span>
                      </button>
                      <button
                        type="button"
                        onClick={() => setRemoveTarget(game)}
                        disabled={isUpdating || removing}
                        className="px-2.5 py-1.5 touch:min-h-10 rounded-lg text-xs font-medium text-txt-danger hover:bg-accent-rose/15 transition-colors disabled:opacity-50"
                      >
                        {t('admin:games.actions.remove')}
                      </button>
                    </div>
                  </div>

                  {game.status === 'error' && game.lastError && (
                    <div
                      role="alert"
                      className="rounded-lg bg-accent-rose/10 border border-accent-rose/25 px-3 py-2 text-xs text-txt-danger break-words"
                    >
                      {game.lastError}
                    </div>
                  )}

                  {game.pendingUpdate && (
                    <div className="rounded-lg bg-accent-amber/10 border border-accent-amber/20 px-3 py-2 text-xs text-txt-secondary space-y-2">
                      <div>{t('admin:games.pending.message', { version: game.pendingUpdate.version })}</div>
                      <PermissionList permissions={game.pendingUpdate.permissions} />
                      <button
                        type="button"
                        onClick={() => void handleUpdate(game, game.pendingUpdate?.permissions)}
                        disabled={isUpdating || removing}
                        className="px-2.5 py-1.5 touch:min-h-10 rounded-lg text-xs font-medium text-txt-primary bg-tint/[0.06] hover:bg-tint/[0.1] transition-colors disabled:opacity-50"
                      >
                        {t('admin:games.pending.approve')}
                      </button>
                    </div>
                  )}

                  <div className="pt-2.5 border-t border-tint/[0.05] space-y-2.5">
                    <div className="flex items-center justify-between gap-3">
                      <span className="text-xs text-txt-secondary">{t('admin:games.toggles.enabled')}</span>
                      <Toggle
                        enabled={!game.disabled}
                        onChange={(enabled) => void handleToggleSetting(game, { disabled: !enabled })}
                        disabled={isSavingSettings}
                        ariaLabel={t('admin:games.toggles.enabledAria', { name: game.name })}
                      />
                    </div>
                    <div className="flex items-center justify-between gap-3">
                      <span className="text-xs text-txt-secondary">{t('admin:games.toggles.autoUpdate')}</span>
                      <Toggle
                        enabled={game.autoUpdate}
                        onChange={(autoUpdate) => void handleToggleSetting(game, { autoUpdate })}
                        disabled={isSavingSettings}
                        ariaLabel={t('admin:games.toggles.autoUpdateAria', { name: game.name })}
                      />
                    </div>
                    <div className="flex items-center justify-between gap-3">
                      <span className="text-xs text-txt-secondary">{t('admin:games.toggles.enabledByDefault')}</span>
                      <Toggle
                        enabled={game.enabledByDefault}
                        onChange={(enabledByDefault) => void handleToggleSetting(game, { enabledByDefault })}
                        disabled={isSavingSettings}
                        ariaLabel={t('admin:games.toggles.enabledByDefaultAria', { name: game.name })}
                      />
                    </div>
                    {game.optionalPermissions.map(({ permission, allowed, undecided }) => (
                      <DirectSwitch
                        key={permission}
                        name={game.name}
                        isAllowed={allowed}
                        isUndecided={undecided}
                        disabled={isSavingSettings}
                        onChange={(isAllowed) => void handleToggleSetting(game, { optionalPermissions: { [permission]: isAllowed } })}
                      />
                    ))}
                    {game.previousVersion && (
                      <button
                        type="button"
                        onClick={() => void handleRollback(game)}
                        disabled={isUpdating || removing}
                        className="px-2.5 py-1.5 touch:min-h-10 rounded-lg text-xs font-medium text-txt-secondary hover:text-txt-primary bg-tint/[0.04] hover:bg-tint/[0.08] transition-colors disabled:opacity-50"
                      >
                        {t('admin:games.actions.rollback', { version: game.previousVersion })}
                      </button>
                    )}
                  </div>
                </div>
              );
            })}
          </div>
        )}
      </div>

      <ConfirmDialog
        isOpen={toConfirm !== null}
        onClose={() => {
          if (!installing) setToConfirm(null);
        }}
        onConfirm={() => void handleInstall()}
        title={
          toConfirm
            ? t('admin:games.install.title', { name: toConfirm.preview.name, version: toConfirm.preview.version })
            : ''
        }
        description={
          toConfirm && (
            <div className="space-y-3">
              <div>{t('admin:games.list.byAuthor', { author: toConfirm.preview.author })}</div>
              {toConfirm.preview.permissions.length === 0 ? (
                <div>{t('admin:games.install.nothing')}</div>
              ) : (
                <div className="space-y-1">
                  <div>{t('admin:games.install.asks')}</div>
                  <PermissionList permissions={toConfirm.preview.permissions} />
                </div>
              )}
              {toConfirm.preview.optionalPermissions.includes('realtime.direct') && (
                <DirectSwitch
                  name={toConfirm.preview.name}
                  isAllowed={isDirectAllowed}
                  disabled={installing}
                  onChange={setIsDirectAllowed}
                />
              )}
              <div>
                {t(toConfirm.preview.signed ? 'admin:games.install.signed' : 'admin:games.install.unsigned')}
              </div>
              <div className="text-xs text-txt-tertiary">{t('admin:games.add.trustNotice')}</div>
            </div>
          )
        }
        confirmLabel={t('admin:games.add.submit')}
        variant="primary"
        loading={installing}
      />

      <ConfirmDialog
        isOpen={removeTarget !== null}
        onClose={() => {
          if (!removing) setRemoveTarget(null);
        }}
        onConfirm={() => void handleConfirmRemove()}
        title={removeTarget ? t('admin:games.removeDialog.title', { name: removeTarget.name }) : ''}
        description={
          removeTarget ? t('admin:games.removeDialog.description', { name: removeTarget.name }) : ''
        }
        confirmLabel={t('admin:games.removeDialog.confirm')}
        variant="danger"
        loading={removing}
      />
    </div>
  );
}
