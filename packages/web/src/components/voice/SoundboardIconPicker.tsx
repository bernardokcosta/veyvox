import { useEffect, useRef, useState } from 'react';
import { createPortal } from 'react-dom';
import { useTranslation } from 'react-i18next';
import { useFloatingPosition } from '../../hooks/useFloatingPosition';
import { usePortalContainer } from '../../hooks/usePortalContainer';
import { useBackLayer } from '../../hooks/useBackLayer';
import { useUIStore } from '../../stores/uiStore';
import { EmojiPicker } from '../chat/EmojiPicker';
import { MobilePickerSheet } from '../chat/MobilePickerSheet';

/** The clip's emoji, as a button that opens the app's emoji picker. */
export function SoundboardIconPicker({ value, disabled, compact = false, onChange }: { value: string; disabled: boolean; compact?: boolean; onChange: (emoji: string) => void }) {
  const { t } = useTranslation('voice');
  const isMobile = useUIStore(s => s.isMobile);
  const [open, setOpen] = useState(false);
  const anchor = useRef<HTMLButtonElement>(null);
  const close = () => setOpen(false);
  const select = (emoji: { native: string }) => { onChange(emoji.native); close(); anchor.current?.focus(); };

  useEffect(() => {
    if (!open) return;
    // Capture: emoji-mart keeps its keys to itself, and the dialog underneath
    // would take this Escape as its own and close with the trim in it.
    const onEscape = (event: KeyboardEvent) => {
      if (event.key !== 'Escape' || event.isComposing) return;
      event.preventDefault();
      event.stopPropagation();
      setOpen(false);
      anchor.current?.focus();
    };
    document.addEventListener('keydown', onEscape, true);
    return () => document.removeEventListener('keydown', onEscape, true);
  }, [open]);

  return <>
    <button ref={anchor} type="button" disabled={disabled} onClick={() => setOpen(!open)} aria-haspopup="dialog" aria-expanded={open}
      title={t('soundboard.emoji')} aria-label={t('soundboard.emoji')}
      className={`${compact ? 'w-11 h-11 rounded-lg text-2xl' : 'w-14 h-14 rounded-xl text-3xl'} shrink-0 flex items-center justify-center bg-surface-input border border-tint/[0.06] shadow-input leading-none overflow-hidden transition-colors enabled:hover:border-accent-primary/40 disabled:opacity-40 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent-primary`}>
      <span aria-hidden="true">{value}</span>
    </button>
    {open && (isMobile
      ? <MobilePickerSheet onClose={close} label={t('soundboard.emoji')}><EmojiPicker mobile stickers={false} onEmojiSelect={select} /></MobilePickerSheet>
      : <IconPopover anchor={anchor} onClose={close} onSelect={select} />)}
  </>;
}

function IconPopover({ anchor, onClose, onSelect }: { anchor: React.RefObject<HTMLButtonElement | null>; onClose: () => void; onSelect: (emoji: { native: string }) => void }) {
  const { t } = useTranslation('voice');
  const ref = useRef<HTMLDivElement>(null);
  const portalContainer = usePortalContainer();
  const { style } = useFloatingPosition(anchor, ref, { placement: 'bottom', align: 'start' });
  useBackLayer(true, onClose);
  useEffect(() => {
    const closeOutside = (event: MouseEvent) => {
      const target = event.target as Node;
      if (!ref.current?.contains(target) && !anchor.current?.contains(target)) onClose();
    };
    document.addEventListener('mousedown', closeOutside);
    return () => document.removeEventListener('mousedown', closeOutside);
  }, [anchor, onClose]);
  return createPortal(
    <div ref={ref} style={style} role="dialog" aria-label={t('soundboard.emoji')} className="glass rounded-xl overflow-hidden">
      <EmojiPicker stickers={false} onEmojiSelect={onSelect} />
    </div>,
    portalContainer,
  );
}
