import { useCallback, useEffect, useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { useVoiceStore } from '../../stores/voiceStore';
import { useSpaceStore } from '../../stores/spaceStore';
import { useSoundboardStore } from '../../stores/soundboardStore';
import { SoundboardQuickPanel } from './SoundboardQuickPanel';

/**
 * The default matches the VoiceControlBar siblings (round 40px buttons).
 * Callers in differently shaped bars (VoiceControls' rectangular row,
 * MobileVoiceFullScreen) pass their own `className`. The glyph is a solid
 * fill like every other bar icon — never an outline style.
 */
const DEFAULT_CLASSNAME =
  'w-10 h-10 flex items-center justify-center rounded-full transition-colors ' +
  'bg-surface-channel text-txt-secondary hover:bg-surface-elevated hover:text-txt-primary';

interface SoundboardButtonProps {
  className?: string;
  /** For a bar that hides itself: the compact panel hangs off this button. */
  onOpenChange?: (open: boolean) => void;
}

export function SoundboardButton({ className = DEFAULT_CLASSNAME, onOpenChange }: SoundboardButtonProps) {
  const { t } = useTranslation('voice');
  const channelId = useVoiceStore(s => s.currentVoiceChannelId);
  const connected = useVoiceStore(s => s.isLiveKitConnected);
  const spaceId = useSpaceStore(s => channelId ? s.channelToSpaceMap.get(channelId) : undefined);
  const fullOpen = useSoundboardStore(s => s.open);
  const [quickOpen, setQuickOpen] = useState(false);
  const anchorRef = useRef<HTMLButtonElement>(null);
  const close = useCallback(() => setQuickOpen(false), []);
  const shown = quickOpen && connected && !!channelId && !!spaceId;

  // Leaving or losing the call closes it for good: it must not come back by itself.
  useEffect(() => setQuickOpen(false), [channelId, spaceId, connected]);
  useEffect(() => { onOpenChange?.(shown); }, [shown, onOpenChange]);

  if (!channelId) return null;
  return <>
    <button ref={anchorRef} type="button" disabled={!connected} onClick={() => setQuickOpen(open => !open)}
      className={`${className} disabled:opacity-40`} title={t('soundboard.title')} aria-label={t('soundboard.title')} aria-haspopup="dialog" aria-expanded={shown || fullOpen}>
      <svg width="20" height="20" viewBox="0 0 24 24" fill="currentColor">
        <path d="M10 20h4V4h-4v16zm-6 0h4v-7H4v7zM16 9v11h4V9h-4z" />
      </svg>
    </button>
    {shown && <SoundboardQuickPanel spaceId={spaceId} channelId={channelId} anchorRef={anchorRef} onClose={close} />}
  </>;
}
