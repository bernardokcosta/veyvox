import { useEffect, useRef, useState, type RefObject } from 'react';
import { createPortal } from 'react-dom';
import { useTranslation } from 'react-i18next';
import type { SoundboardSound } from '@veyvox/shared/src/soundboard';
import { useSoundboard } from '../../hooks/useSoundboard';
import { useBackLayer } from '../../hooks/useBackLayer';
import { useFloatingPosition } from '../../hooks/useFloatingPosition';
import { usePortalContainer } from '../../hooks/usePortalContainer';
import { useAuthStore } from '../../stores/authStore';
import { useUIStore } from '../../stores/uiStore';
import { soundboardKey, useSoundboardPreferences, useSoundboardStore } from '../../stores/soundboardStore';
import { describeError } from '../../i18n/errors';
import { isTouchFirst } from '../../platform/touchInput';
import { Modal } from '../ui/Modal';
import { SoundboardVolume } from './SoundboardVolume';
import { ExpandIcon, PlayingBars } from './soundboardIcons';

/** A catalog this short fits without scrolling, so it needs no search field. */
const SEARCH_FROM = 11;

interface QuickPanelProps {
  spaceId: string;
  channelId: string;
  anchorRef: RefObject<HTMLButtonElement | null>;
  onClose: () => void;
}

/**
 * The compact soundboard: the clips, a search and the volume, beside the button
 * that opened it. Adding, trimming, shortcuts and deletion are in the full
 * panel, one button away. A bottom sheet on phones.
 */
export function SoundboardQuickPanel(props: QuickPanelProps) {
  const isMobile = useUIStore(s => s.isMobile);
  if (isMobile) {
    return <Modal isOpen onClose={props.onClose} mobileStyle="sheet"><QuickPanelContent {...props} /></Modal>;
  }
  return <QuickPopover {...props} />;
}

function QuickPopover(props: QuickPanelProps) {
  const { anchorRef, onClose } = props;
  const { t } = useTranslation('voice');
  const ref = useRef<HTMLDivElement>(null);
  const portalContainer = usePortalContainer();
  const { style } = useFloatingPosition(anchorRef, ref, { placement: 'top', offset: 12 });
  useBackLayer(true, onClose);

  useEffect(() => {
    const closeOutside = (event: MouseEvent) => {
      const target = event.target as Node;
      // The anchor's own click toggles the panel; closing here first would make
      // that click open it again.
      if (anchorRef.current?.contains(target) || ref.current?.contains(target)) return;
      onClose();
    };
    const closeOnEscape = (event: KeyboardEvent) => {
      if (event.key !== 'Escape') return;
      // Stops before the control bar's window listener, which leaves fullscreen.
      event.preventDefault();
      event.stopPropagation();
      onClose();
      anchorRef.current?.focus();
    };
    document.addEventListener('mousedown', closeOutside);
    document.addEventListener('keydown', closeOnEscape);
    return () => {
      document.removeEventListener('mousedown', closeOutside);
      document.removeEventListener('keydown', closeOnEscape);
    };
  }, [anchorRef, onClose]);

  return createPortal(
    <div ref={ref} style={style} role="dialog" aria-label={t('soundboard.title')} className="w-[348px] max-w-[calc(100*var(--app-vw)-16px)] glass rounded-xl p-3">
      <QuickPanelContent {...props} />
    </div>,
    portalContainer,
  );
}

function QuickPanelContent({ spaceId, channelId, anchorRef, onClose }: QuickPanelProps) {
  const { t } = useTranslation(['voice', 'common']);
  const { document: catalog, error: loadError, reload, canPlay, playbackBusy } = useSoundboard(spaceId, channelId);
  const favorites = useSoundboardPreferences(s => s.favorites);
  const playingId = useSoundboardStore(s => s.playingId);
  const sessionRevision = useAuthStore(s => s.sessionRevision);
  const [query, setQuery] = useState('');
  const [error, setError] = useState('');
  const root = useRef<HTMLDivElement>(null);
  const loaded = catalog !== undefined;

  useEffect(() => {
    // A finger would only raise the keyboard over the sounds.
    if (!loaded || isTouchFirst()) return;
    const first = ['input[type="search"]', '[data-sound]:not(:disabled)', 'button']
      .map(selector => root.current?.querySelector<HTMLElement>(selector)).find(Boolean);
    first?.focus();
  }, [loaded]);

  const openFull = () => {
    // The full panel gives focus back to whatever had it, and this one is gone by then.
    anchorRef.current?.focus();
    onClose();
    useSoundboardStore.getState().setOpen(true);
  };
  const play = async (id: string) => {
    setError('');
    try { await useSoundboardStore.getState().play(spaceId, id, channelId); }
    catch (cause) { if (sessionRevision === useAuthStore.getState().sessionRevision) setError(describeError(cause)); }
  };

  const prefix = `${soundboardKey(spaceId)}:`;
  const sounds = catalog?.sounds ?? [];
  const searchable = sounds.length >= SEARCH_FROM;
  const term = query.trim().toLowerCase();
  const found = searchable && term ? sounds.filter(sound => sound.name.toLowerCase().includes(term)) : sounds;
  const starred = found.filter(sound => favorites[prefix + sound.id]);
  const others = found.filter(sound => !favorites[prefix + sound.id]);
  const enabled = canPlay && !!catalog?.settings.enabled;

  const tile = (sound: SoundboardSound) => {
    const available = enabled && sound.durationSeconds <= (catalog?.settings.maxDurationSeconds ?? 0);
    const playing = playingId === sound.id;
    return (
      <button key={sound.id} type="button" data-sound disabled={!available || playbackBusy} onClick={() => void play(sound.id)}
        title={sound.name} aria-label={t('voice:soundboard.playNamed', { name: sound.name })}
        className={`min-w-0 min-h-11 flex items-center gap-2 px-2 py-1.5 rounded-lg text-left transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-accent-primary ${
          playing ? 'bg-accent-primary/20' : 'bg-tint/[0.05] enabled:hover:bg-accent-primary/15 enabled:active:bg-accent-primary/25'
        } ${available ? '' : 'opacity-40'}`}>
        <span aria-hidden="true" className="w-6 shrink-0 text-center text-lg leading-none truncate">{sound.emoji}</span>
        <span dir="auto" className="flex-1 min-w-0 text-xs leading-tight text-txt-primary line-clamp-2 [overflow-wrap:anywhere]">{sound.name}</span>
        {playing && <PlayingBars />}
      </button>
    );
  };

  return (
    <div ref={root} className="flex flex-col gap-3">
      <div className="flex items-center justify-between gap-2">
        <h2 className="min-w-0 truncate text-sm font-semibold text-txt-primary">{t('voice:soundboard.title')}</h2>
        <button type="button" onClick={openFull} title={t('voice:soundboard.openFull')} aria-label={t('voice:soundboard.openFull')}
          className="w-8 h-8 touch:w-10 touch:h-10 -my-1 shrink-0 flex items-center justify-center rounded-lg text-txt-secondary hover:text-txt-primary hover:bg-interactive-hover transition-colors focus-visible:ring-2 focus-visible:ring-accent-primary">
          <ExpandIcon />
        </button>
      </div>
      {searchable && (
        <input type="search" value={query} onChange={e => setQuery(e.target.value)} placeholder={t('voice:soundboard.search')}
          aria-label={t('voice:soundboard.search')} className="input-search w-full" />
      )}
      {catalog && !catalog.settings.enabled && <p className="text-xs text-txt-warning">{t('voice:soundboard.disabled')}</p>}
      {catalog?.settings.enabled && !canPlay && <p className="text-xs text-txt-warning">{t('voice:soundboard.cannotPlay')}</p>}
      {error && <p role="alert" className="text-xs text-txt-danger">{error}</p>}
      {/* The panel grows upwards from its button. A fixed height keeps the search field still while its results change. */}
      <div className={`-mx-1 px-1 overflow-y-auto scrollbar-thin ${searchable ? 'h-[calc(45*var(--app-vh))] max-h-80' : 'max-h-80'}`}>
        {!catalog ? (
          <div role="status" className="py-8 text-center text-sm text-txt-tertiary">
            {loadError
              ? <><p className="text-txt-danger">{describeError(loadError)}</p><button type="button" onClick={() => void reload()} className="mt-2 touch:min-h-10 text-accent-primary">{t('common:actions.retry')}</button></>
              : t('common:states.loading')}
          </div>
        ) : found.length === 0 ? (
          <p className="py-8 text-center text-sm text-txt-tertiary">{sounds.length ? t('voice:soundboard.noResults') : t('voice:soundboard.empty')}</p>
        ) : (
          <>
            {starred.length > 0 && <Heading>{t('voice:soundboard.favorites')}</Heading>}
            {starred.length > 0 && <div className="grid grid-cols-2 gap-1.5">{starred.map(tile)}</div>}
            {starred.length > 0 && others.length > 0 && <Heading className="mt-3">{t('voice:soundboard.allSounds')}</Heading>}
            {others.length > 0 && <div className="grid grid-cols-2 gap-1.5">{others.map(tile)}</div>}
          </>
        )}
      </div>
      <div className="border-t border-tint/[0.06] pt-2"><SoundboardVolume /></div>
    </div>
  );
}

function Heading({ className = '', children }: { className?: string; children: string }) {
  return <h3 className={`mb-1.5 text-xs font-medium text-txt-tertiary ${className}`}>{children}</h3>;
}
