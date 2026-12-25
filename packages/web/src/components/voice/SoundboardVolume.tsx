import { useId } from 'react';
import { useTranslation } from 'react-i18next';
import { stopSoundboardPlayback } from '../../audio/soundboardPlayback';
import { useSoundboardPreferences, useSoundboardStore } from '../../stores/soundboardStore';
import { useFormatters } from '../../i18n/formatters';
import { StopIcon } from './soundboardIcons';

export const SOUNDBOARD_SLIDER = 'flex-1 min-w-0 h-1.5 rounded-full appearance-none bg-tint/10 accent-accent-primary cursor-pointer '
  + '[&::-webkit-slider-thumb]:appearance-none [&::-webkit-slider-thumb]:w-3.5 [&::-webkit-slider-thumb]:h-3.5 '
  + '[&::-webkit-slider-thumb]:rounded-full [&::-webkit-slider-thumb]:bg-accent-primary '
  + 'focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent-primary';

/** How loud this client hears clips, and the stop that silences the current one here only. */
export function SoundboardVolume() {
  const { t } = useTranslation('voice');
  const { formatPercent } = useFormatters();
  const id = useId();
  const volume = useSoundboardPreferences(s => s.volume);
  const playing = useSoundboardStore(s => s.playingId !== null);
  return (
    <div className="flex items-center gap-3 min-w-0">
      <label htmlFor={id} className="text-xs text-txt-secondary truncate shrink min-w-0">{t('soundboard.volume')}</label>
      <input id={id} type="range" min={0} max={100} value={volume}
        onChange={e => useSoundboardPreferences.getState().setVolume(Number(e.target.value))} className={SOUNDBOARD_SLIDER} />
      <span className="w-10 text-right text-xs tabular-nums text-txt-tertiary">{formatPercent(volume)}</span>
      <button type="button" disabled={!playing} onClick={stopSoundboardPlayback} title={t('soundboard.stop')} aria-label={t('soundboard.stop')}
        className="w-8 h-8 touch:w-10 touch:h-10 shrink-0 flex items-center justify-center rounded-lg text-txt-secondary enabled:hover:bg-interactive-hover enabled:hover:text-txt-primary disabled:opacity-40 transition-colors focus-visible:ring-2 focus-visible:ring-accent-primary">
        <StopIcon />
      </button>
    </div>
  );
}
