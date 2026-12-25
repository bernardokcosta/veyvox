import { useState } from 'react';
import { useTranslation } from 'react-i18next';
import { useSoundboard } from '../../hooks/useSoundboard';
import { useFileDropZone } from '../../hooks/useFileDropZone';
import { useAuthStore } from '../../stores/authStore';
import { useSpaceStore } from '../../stores/spaceStore';
import { useUIStore } from '../../stores/uiStore';
import { soundboardKey, useSoundboardPreferences, useSoundboardStore, type SoundShortcut } from '../../stores/soundboardStore';
import { hasPermissionBit, PermissionBits } from '../../utils/permissions';
import { sameShortcut, conflictsWithVoiceShortcut } from '../../utils/soundboardShortcuts';
import { api } from '../../api/client';
import { describeError } from '../../i18n/errors';
import { useFormatters } from '../../i18n/formatters';
import { receiveSoundboardPlay, stopSoundboardPlayback } from '../../audio/soundboardPlayback';
import { SoundboardCard, type SoundLabel } from './SoundboardCard';
import { SoundboardUpload } from './SoundboardUpload';
import { SoundboardVolume } from './SoundboardVolume';
import { PlusIcon, SearchIcon, UploadIcon } from './soundboardIcons';

/**
 * Every sound of a space with all its actions. In a call (`channelId`) it fills
 * the full soundboard dialog and scrolls by itself; in Space Settings it is part
 * of the page and only manages. Adding a sound takes the list's place.
 */
export function SoundboardLibrary({ spaceId, channelId }: { spaceId: string; channelId?: string }) {
  const { t } = useTranslation(['voice', 'common']);
  const { formatNumber } = useFormatters();
  const { document: catalog, loading, error: loadError, reload, canPlay, playbackBusy } = useSoundboard(spaceId, channelId);
  const [query, setQuery] = useState('');
  const [onlyFavorites, setOnlyFavorites] = useState(false);
  // `id` starts the editor over when another file is dropped on it.
  const [adding, setAdding] = useState<{ id: number; file?: File } | null>(null);
  const [region, setRegion] = useState<HTMLElement | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState('');
  const shortcuts = useSoundboardPreferences(s => s.shortcuts);
  const favorites = useSoundboardPreferences(s => s.favorites);
  const playingId = useSoundboardStore(s => s.playingId);
  const isMobile = useUIStore(s => s.isMobile);
  const spacePerms = useSpaceStore(s => s.spacePermissions.get(spaceId));
  const myId = useAuthStore(s => s.user?.id);
  const sessionRevision = useAuthStore(s => s.sessionRevision);
  const current = () => sessionRevision === useAuthStore.getState().sessionRevision;
  const manager = hasPermissionBit(spacePerms, PermissionBits.MANAGE_SPACE);
  const canUpload = !!catalog?.settings.enabled
    && (manager || (catalog.settings.allowMemberUploads && hasPermissionBit(spacePerms, PermissionBits.ATTACH_FILES)));
  const full = !!catalog && catalog.sounds.length >= catalog.settings.maxSounds;
  const startAdding = (file?: File) => { setError(''); setAdding(previous => ({ id: (previous?.id ?? 0) + 1, file })); };
  const dropping = useFileDropZone(region, {
    enabled: canUpload && !full,
    onDrop: transfer => { const file = transfer.files[0]; if (file) startAdding(file); },
  });

  if (!catalog) return <div className="py-6 space-y-3 text-txt-tertiary" role="status">
    {loadError ? <><p className="text-txt-danger">{describeError(loadError)}</p><button type="button" onClick={() => void reload()} className="touch:min-h-10 text-accent-primary">{t('common:actions.retry')}</button></> : t('common:states.loading')}
  </div>;

  const { settings, sounds } = catalog;
  const prefix = `${soundboardKey(spaceId)}:`;
  const term = query.trim().toLowerCase();
  const shown = sounds.filter(sound => sound.name.toLowerCase().includes(term) && (!onlyFavorites || favorites[prefix + sound.id]));

  const play = async (id: string) => {
    if (!channelId) return;
    setError('');
    try { await useSoundboardStore.getState().play(spaceId, id, channelId); }
    catch (cause) { if (current()) setError(describeError(cause)); }
  };
  /** Sends one change and reads the catalog again. False when it was refused. */
  const change = async (send: () => Promise<unknown>): Promise<boolean> => {
    if (busy) return false;
    setBusy(true); setError('');
    try {
      await send();
      if (current()) await reload();
      return true;
    }
    catch (cause) { if (current()) setError(describeError(cause)); return false; }
    finally { if (current()) setBusy(false); }
  };
  const edit = (id: string, label: SoundLabel) => change(() => api.soundboard.update(spaceId, id, label));
  const remove = (id: string) => change(async () => {
    await api.soundboard.remove(spaceId, id);
    if (current()) useSoundboardPreferences.getState().forget(prefix + id);
  });
  const bind = (id: string, shortcut: SoundShortcut | null): boolean => {
    const taken = shortcut !== null && (conflictsWithVoiceShortcut(shortcut) || sounds.some(other => {
      const binding = shortcuts[prefix + other.id];
      return other.id !== id && binding !== undefined && sameShortcut(binding, shortcut);
    }));
    if (taken) { setError(t('voice:soundboard.shortcutConflict')); return false; }
    setError('');
    useSoundboardPreferences.getState().setShortcut(prefix + id, shortcut);
    return true;
  };

  const dropOverlay = dropping && (
    <div className="drop-scrim absolute inset-0 z-10 flex items-center justify-center rounded-xl border-2 border-dashed border-accent-primary/50 pointer-events-none">
      <span className="glass-bubble flex items-center gap-2 rounded-full px-4 py-2 text-sm font-medium text-txt-primary"><UploadIcon />{t('voice:soundboard.dropToAdd')}</span>
    </div>
  );

  if (adding) return <div ref={setRegion} className="relative flex-1 min-h-0 flex flex-col">
    <SoundboardUpload key={adding.id} spaceId={spaceId} maxDuration={settings.maxDurationSeconds} initialFile={adding.file}
      onCancel={() => setAdding(null)} onDone={() => { setAdding(null); void reload(); }} />
    {dropOverlay}
  </div>;

  const addButton = canUpload && (
    <button type="button" disabled={full} onClick={() => startAdding()}
      className="shrink-0 flex items-center gap-1.5 px-3 h-9 touch:h-10 rounded-lg bg-accent-primary hover:bg-accent-primary-hover text-white text-sm font-medium transition-colors disabled:opacity-40 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent-primary focus-visible:ring-offset-2 focus-visible:ring-offset-surface-elevated">
      <PlusIcon />{t('voice:soundboard.add')}
    </button>
  );

  return <div ref={setRegion} className="relative flex-1 min-h-0 flex flex-col gap-3">
    {!channelId && <p className="text-sm text-txt-tertiary">{t('voice:soundboard.manageDescription')}</p>}
    {!settings.enabled && <p className="rounded-lg bg-accent-amber/10 px-3 py-2 text-sm text-txt-warning">{t('voice:soundboard.disabled')}</p>}
    {channelId && settings.enabled && !canPlay && <p className="rounded-lg bg-accent-amber/10 px-3 py-2 text-sm text-txt-warning">{t('voice:soundboard.cannotPlay')}</p>}

    <div className="flex items-center gap-2">
      <div className="relative flex-1 min-w-0">
        <span className="absolute left-2.5 inset-y-0 flex items-center text-txt-tertiary pointer-events-none"><SearchIcon size={16} /></span>
        <input type="search" value={query} onChange={e => setQuery(e.target.value)} placeholder={t('voice:soundboard.search')} aria-label={t('voice:soundboard.search')}
          className="input-search w-full h-9 touch:h-10 !pl-8" />
      </div>
      {addButton}
    </div>

    <div className="flex flex-wrap items-center justify-between gap-x-3 gap-y-1">
      <div className="flex items-center gap-1">
        {[false, true].map(favoritesTab => (
          <button key={String(favoritesTab)} type="button" aria-pressed={onlyFavorites === favoritesTab} onClick={() => setOnlyFavorites(favoritesTab)}
            className={`rounded-md px-3 py-1 touch:min-h-10 text-[13px] font-medium transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent-primary ${
              onlyFavorites === favoritesTab ? 'bg-interactive-selected text-txt-primary' : 'text-txt-tertiary hover:bg-interactive-hover hover:text-txt-secondary'
            }`}>
            {favoritesTab ? t('voice:soundboard.favorites') : t('voice:soundboard.allSounds')}
          </button>
        ))}
      </div>
      <p className="text-xs text-txt-tertiary tabular-nums">
        <span className={full ? 'text-txt-warning' : ''}>{formatNumber(sounds.length)} / {formatNumber(settings.maxSounds)}</span>
        {` · ${t('voice:soundboard.limit', { max: formatNumber(settings.maxDurationSeconds) })}`}
      </p>
    </div>
    {error && <p role="alert" className="text-sm text-txt-danger">{error}</p>}

    <div className="flex-1 min-h-0 -mx-1 px-1 py-0.5 overflow-y-auto scrollbar-thin" aria-busy={loading}>
      {shown.length > 0 ? (
        <div className="card-grid !gap-2">
          {shown.map(sound => {
            const overLimit = sound.durationSeconds > settings.maxDurationSeconds;
            const playing = playingId === sound.id;
            return <SoundboardCard key={sound.id} sound={sound} overLimit={overLimit}
              call={channelId ? {
                playable: canPlay && settings.enabled && !overLimit, waiting: playbackBusy, playing,
                onPlay: () => void play(sound.id),
                onPreview: () => { if (playing) stopSoundboardPlayback(); else void receiveSoundboardPlay(channelId, spaceId, sound); },
              } : undefined}
              favorite={!!favorites[prefix + sound.id]} onToggleFavorite={() => useSoundboardPreferences.getState().toggleFavorite(prefix + sound.id)}
              shortcut={channelId && !isMobile ? { binding: shortcuts[prefix + sound.id], onChange: shortcut => bind(sound.id, shortcut) } : undefined}
              manage={manager || sound.uploaderId === myId
                ? { busy, onEdit: label => edit(sound.id, label), onDelete: () => void remove(sound.id) } : undefined} />;
          })}
        </div>
      ) : (
        <div className="py-12 flex flex-col items-center gap-2 text-center text-txt-tertiary">
          {!sounds.length && canUpload && <UploadIcon size={28} />}
          <p className="text-sm">{!sounds.length ? t('voice:soundboard.empty') : term ? t('voice:soundboard.noResults') : t('voice:soundboard.noFavorites')}</p>
        </div>
      )}
    </div>

    {channelId && <div className="border-t border-tint/[0.06] pt-3 space-y-2">
      <SoundboardVolume />
      {!isMobile && <p className="text-xs text-txt-tertiary">{t('voice:soundboard.shortcutHint')}</p>}
    </div>}
    {dropOverlay}
  </div>;
}
