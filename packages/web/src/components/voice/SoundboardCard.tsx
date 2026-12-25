import { useState, type FormEvent, type KeyboardEvent, type ReactNode } from 'react';
import { useTranslation } from 'react-i18next';
import { MAX_SOUNDBOARD_NAME, type SoundboardSound } from '@veyvox/shared/src/soundboard';
import type { SoundShortcut } from '../../stores/soundboardStore';
import { shortcutFromEvent } from '../../utils/soundboardShortcuts';
import { useFormatters } from '../../i18n/formatters';
import { SoundboardIconPicker } from './SoundboardIconPicker';
import { HeadphonesIcon, PencilIcon, PlayIcon, PlayingBars, StarIcon, StopIcon, TrashIcon } from './soundboardIcons';

export interface SoundLabel { name: string; emoji: string }

interface SoundboardCardProps {
  sound: SoundboardSound;
  /** Absent outside a call (Space Settings), where nothing can be played. */
  call?: {
    playable: boolean;
    /** Playable, but a play is in flight or cooling down. */
    waiting: boolean;
    playing: boolean;
    onPlay: () => void;
    onPreview: () => void;
  };
  overLimit: boolean;
  favorite: boolean;
  onToggleFavorite: () => void;
  /** Absent where there is no keyboard to bind. */
  shortcut?: {
    binding: SoundShortcut | undefined;
    onChange: (shortcut: SoundShortcut | null) => boolean;
  };
  /** Absent when this member may not change the sound. */
  manage?: {
    /** Whether it was saved. The card keeps its form open otherwise. */
    onEdit: (label: SoundLabel) => Promise<boolean>;
    onDelete: () => void;
    /** A change to some sound is on its way. */
    busy: boolean;
  };
}

export function SoundboardCard({ sound, call, overLimit, favorite, onToggleFavorite, shortcut, manage }: SoundboardCardProps) {
  const { t } = useTranslation(['voice', 'common']);
  const { formatNumber } = useFormatters();
  const [mode, setMode] = useState<'view' | 'edit' | 'delete'>('view');
  // The button a form replaced gets the focus back when the form closes.
  const [left, setLeft] = useState<'edit' | 'delete' | null>(null);
  const back = () => { if (mode !== 'view') setLeft(mode); setMode('view'); };
  const { name } = sound;

  if (mode === 'edit' && manage) return (
    <div className="min-w-0 rounded-xl border border-accent-primary/40 bg-surface-channel p-2">
      <EditForm sound={sound} busy={manage.busy} onSave={manage.onEdit} onClose={back} />
    </div>
  );

  const summary = <>
    <span aria-hidden="true" className="w-11 h-11 shrink-0 flex items-center justify-center rounded-lg bg-tint/[0.06] text-2xl leading-none overflow-hidden">{sound.emoji}</span>
    <span className="flex-1 min-w-0">
      <span dir="auto" className="block truncate text-sm font-medium text-txt-primary" title={name}>{name}</span>
      <span className="block truncate text-xs text-txt-tertiary">{t('voice:soundboard.selection', { duration: formatNumber(Math.round(sound.durationSeconds * 100) / 100) })}</span>
    </span>
  </>;

  return (
    <div className={`min-w-0 rounded-xl border p-2 transition-colors ${
      call?.playing ? 'border-accent-primary/40 bg-accent-primary/10' : 'border-tint/[0.06] bg-surface-channel'
    }`}>
      {call ? (
        <button type="button" disabled={!call.playable || call.waiting} onClick={call.onPlay} aria-label={t('voice:soundboard.playNamed', { name })}
          className={`group w-full flex items-center gap-3 p-1 rounded-lg text-left transition-colors enabled:hover:bg-interactive-hover focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent-primary ${call.playable ? '' : 'opacity-40'}`}>
          {summary}
          <span className="w-6 mr-1 shrink-0 flex justify-center text-txt-faint group-enabled:group-hover:text-accent-primary transition-colors">
            {call.playing ? <PlayingBars /> : <PlayIcon size={20} />}
          </span>
        </button>
      ) : <div className="flex items-center gap-3 p-1">{summary}</div>}
      {overLimit && <p className="px-1 pt-1 text-xs text-txt-warning">{t('voice:soundboard.overLimit')}</p>}

      {mode === 'delete' && manage ? (
        <div className="mt-1 min-h-8 flex flex-wrap items-center gap-x-1 px-1 text-xs">
          <p className="flex-1 min-w-[8rem] text-txt-secondary">{t('voice:soundboard.deleteConfirm')}</p>
          <button type="button" autoFocus disabled={manage.busy} onClick={back}
            className="h-8 touch:h-10 px-2.5 rounded-lg text-txt-secondary hover:bg-interactive-hover disabled:opacity-40 focus-visible:ring-2 focus-visible:ring-accent-primary">{t('common:actions.cancel')}</button>
          <button type="button" disabled={manage.busy} onClick={manage.onDelete}
            className="h-8 touch:h-10 px-2.5 rounded-lg font-medium text-txt-danger bg-accent-rose/15 hover:bg-accent-rose/25 disabled:opacity-40 focus-visible:ring-2 focus-visible:ring-accent-rose">{t('common:actions.delete')}</button>
        </div>
      ) : (
        <div className="mt-1 flex items-center gap-0.5">
          <div className="flex-1 min-w-0">{shortcut && <ShortcutField name={name} {...shortcut} />}</div>
          {call && (
            <CardAction label={call.playing ? t('voice:soundboard.stop') : t('voice:soundboard.previewNamed', { name })}
              title={call.playing ? t('voice:soundboard.stop') : t('voice:soundboard.preview')} onClick={call.onPreview}>
              {call.playing ? <StopIcon /> : <HeadphonesIcon />}
            </CardAction>
          )}
          <CardAction label={favorite ? t('voice:soundboard.favoriteRemove', { name }) : t('voice:soundboard.favoriteAdd', { name })}
            pressed={favorite} onClick={onToggleFavorite}>
            <StarIcon filled={favorite} />
          </CardAction>
          {manage && <>
            <CardAction label={t('voice:soundboard.editNamed', { name })} title={t('common:actions.edit')} autoFocus={left === 'edit'} onClick={() => setMode('edit')}>
              <PencilIcon />
            </CardAction>
            <CardAction label={t('voice:soundboard.deleteNamed', { name })} title={t('common:actions.delete')} danger autoFocus={left === 'delete'} onClick={() => setMode('delete')}>
              <TrashIcon />
            </CardAction>
          </>}
        </div>
      )}
    </div>
  );
}

function EditForm({ sound, busy, onSave, onClose }: { sound: SoundboardSound; busy: boolean; onSave: (label: SoundLabel) => Promise<boolean>; onClose: () => void }) {
  const { t } = useTranslation(['voice', 'common']);
  const [name, setName] = useState(sound.name);
  const [emoji, setEmoji] = useState(sound.emoji);
  const submit = async (event: FormEvent) => {
    event.preventDefault();
    const label = { name: name.trim(), emoji };
    if (!label.name || busy) return;
    if ((label.name === sound.name && emoji === sound.emoji) || await onSave(label)) onClose();
  };
  const onKeyDown = (event: KeyboardEvent) => {
    if (event.key !== 'Escape' || event.nativeEvent.isComposing) return;
    // The dialog underneath would close on this Escape.
    event.preventDefault();
    event.stopPropagation();
    if (!busy) onClose();
  };
  return (
    <form onSubmit={event => void submit(event)} onKeyDown={onKeyDown}>
      <div className="flex items-center gap-3 p-1">
        <SoundboardIconPicker compact value={emoji} disabled={busy} onChange={setEmoji} />
        <input autoFocus onFocus={event => event.currentTarget.select()} value={name} onChange={event => setName(event.target.value)} maxLength={MAX_SOUNDBOARD_NAME}
          disabled={busy} aria-label={t('voice:soundboard.name')} dir="auto" className="input-standard flex-1 min-w-0 h-9 touch:h-10" />
      </div>
      <div className="mt-1 flex justify-end gap-1 text-xs">
        <button type="button" disabled={busy} onClick={onClose}
          className="h-8 touch:h-10 px-2.5 rounded-lg text-txt-secondary hover:bg-interactive-hover disabled:opacity-40 focus-visible:ring-2 focus-visible:ring-accent-primary">{t('common:actions.cancel')}</button>
        <button type="submit" disabled={busy || !name.trim()}
          className="h-8 touch:h-10 px-3 rounded-lg font-medium bg-accent-primary enabled:hover:bg-accent-primary-hover text-white transition-colors disabled:opacity-40 focus-visible:ring-2 focus-visible:ring-accent-primary">{t('common:actions.save')}</button>
      </div>
    </form>
  );
}

function CardAction({ label, title = label, pressed, danger = false, autoFocus, onClick, children }: {
  label: string; title?: string; pressed?: boolean; danger?: boolean; autoFocus?: boolean; onClick: () => void; children: ReactNode;
}) {
  return (
    <button type="button" aria-label={label} title={title} aria-pressed={pressed} autoFocus={autoFocus} onClick={onClick}
      className={`w-8 h-8 touch:w-10 touch:h-10 shrink-0 flex items-center justify-center rounded-lg transition-colors hover:bg-interactive-hover focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent-primary ${
        pressed ? 'text-accent-primary' : `text-txt-tertiary ${danger ? 'hover:text-txt-danger' : 'hover:text-txt-primary'}`
      }`}>
      {children}
    </button>
  );
}

function ShortcutField({ name, binding, onChange }: { name: string; binding: SoundShortcut | undefined; onChange: (shortcut: SoundShortcut | null) => boolean }) {
  const { t } = useTranslation('voice');
  const [recording, setRecording] = useState(false);
  const onKeyDown = (event: KeyboardEvent<HTMLInputElement>) => {
    event.stopPropagation();
    if (event.key === 'Tab') { setRecording(false); return; }
    event.preventDefault();
    if (event.key === 'Escape') { setRecording(false); event.currentTarget.blur(); return; }
    if (event.key === 'Backspace' || event.key === 'Delete') { onChange(null); return; }
    const shortcut = shortcutFromEvent(event.nativeEvent);
    if (!shortcut || !onChange(shortcut)) return;
    setRecording(false); event.currentTarget.blur();
  };
  return (
    <div className="flex items-center">
      <input readOnly data-keybind-capture value={recording ? t('soundboard.pressKey') : binding?.label ?? ''}
        placeholder={t('soundboard.shortcut')} aria-label={t('soundboard.shortcutNamed', { name })}
        onFocus={() => setRecording(true)} onBlur={() => setRecording(false)} onKeyDown={onKeyDown}
        className={`input-embedded min-w-0 w-full h-8 touch:h-10 px-2 rounded-lg text-xs truncate cursor-pointer transition-colors hover:bg-interactive-hover focus:bg-surface-input focus:ring-1 focus:ring-accent-primary ${binding && !recording ? 'font-medium' : ''}`} />
      {binding && !recording && (
        <button type="button" onClick={() => onChange(null)} title={t('soundboard.clearShortcut')} aria-label={t('soundboard.clearShortcut')}
          className="w-7 h-8 touch:w-10 touch:h-10 shrink-0 flex items-center justify-center rounded-lg text-txt-tertiary hover:text-txt-primary hover:bg-interactive-hover focus-visible:ring-2 focus-visible:ring-accent-primary">
          <svg width="12" height="12" viewBox="0 0 24 24" fill="currentColor" aria-hidden="true"><path d="M18.4 4L12 10.4L5.6 4L4 5.6L10.4 12L4 18.4L5.6 20L12 13.6L18.4 20L20 18.4L13.6 12L20 5.6L18.4 4Z" /></svg>
        </button>
      )}
    </div>
  );
}
