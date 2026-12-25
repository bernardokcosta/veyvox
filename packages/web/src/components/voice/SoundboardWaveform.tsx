import { useLayoutEffect, useMemo, useRef, useState, type KeyboardEvent, type PointerEvent, type ReactNode, type RefObject } from 'react';
import { useTranslation } from 'react-i18next';
import { useFormatters } from '../../i18n/formatters';
import { useUIStore } from '../../stores/uiStore';
import { dragSelection, grabSelection, rulerTicks, waveformPeaks, type Selection, type SelectionGrab } from '../../utils/soundboardSelection';
import { MinusIcon, PlusIcon } from './soundboardIcons';

/** Closest zoom: about this many seconds across the whole view. */
const CLOSEST_VIEW_SECONDS = 2;
const MAX_ZOOM = 64;

interface SoundboardWaveformProps {
  buffer: AudioBuffer;
  selection: Selection;
  maxDuration: number;
  /** Scales the drawing the way the clip volume will scale the sound. */
  volume: number;
  disabled: boolean;
  /** Moved by the preview while it plays; hidden otherwise. */
  playheadRef: RefObject<HTMLDivElement | null>;
  playing: boolean;
  onChange: (selection: Selection) => void;
  /** Sits on the row of the zoom buttons. */
  children?: ReactNode;
}

/**
 * The trimmer. Drag an edge to trim, the middle to move the selection, and
 * anywhere else to select again. The ruler under the waveform does not take
 * drags, so a finger can scroll a zoomed waveform by it.
 */
export function SoundboardWaveform({ buffer, selection, maxDuration, volume, disabled, playheadRef, playing, onChange, children }: SoundboardWaveformProps) {
  const { t } = useTranslation('voice');
  const { formatDuration, formatNumber } = useFormatters();
  const isMobile = useUIStore(s => s.isMobile);
  const [zoom, setZoom] = useState(1);
  const scroller = useRef<HTMLDivElement>(null);
  const grab = useRef<SelectionGrab | null>(null);
  const total = buffer.duration;
  const limits = { total, max: maxDuration };
  const { start, end } = selection;
  const canZoomIn = zoom < MAX_ZOOM && total / zoom > CLOSEST_VIEW_SECONDS;

  const bars = (isMobile ? 80 : 180) * zoom;
  const peaks = useMemo(() => waveformPeaks(buffer, bars), [buffer, bars]);
  const path = useMemo(() => peaks.map((peak, index) => {
    const height = Math.max(3, Math.min(100, peak * volume * 100));
    return `M${index + 0.2} ${(100 - height) / 2}h.6v${height}h-.6z`;
  }).join(''), [peaks, volume]);
  const ticks = useMemo(() => rulerTicks(total, (isMobile ? 320 : 800) * zoom, 64), [total, zoom, isMobile]);

  // Zooming keeps the selection in view; moving the selection must not scroll by itself.
  const center = useRef(0);
  center.current = (start + end) / 2 / total;
  useLayoutEffect(() => {
    const element = scroller.current;
    if (element) element.scrollLeft = center.current * element.scrollWidth - element.clientWidth / 2;
  }, [zoom]);

  const timeAt = (event: PointerEvent<HTMLDivElement>) => {
    const rect = event.currentTarget.getBoundingClientRect();
    return Math.min(1, Math.max(0, (event.clientX - rect.left) / Math.max(1, rect.width))) * total;
  };
  const onPointerDown = (event: PointerEvent<HTMLDivElement>) => {
    if (disabled || event.button > 0) return;
    event.currentTarget.setPointerCapture?.(event.pointerId);
    const edge = (event.target as HTMLElement).closest<HTMLElement>('[data-edge]')?.dataset.edge;
    grab.current = grabSelection(selection, limits, timeAt(event), edge === 'start' || edge === 'end' ? edge : undefined);
  };
  const onPointerMove = (event: PointerEvent<HTMLDivElement>) => {
    if (disabled || !grab.current) return;
    const next = dragSelection(selection, limits, grab.current, timeAt(event));
    if (next.start !== start || next.end !== end) onChange(next);
  };
  const release = () => { grab.current = null; };
  const nudge = (edge: 'start' | 'end', event: KeyboardEvent) => {
    const direction = event.key === 'ArrowLeft' || event.key === 'ArrowDown' ? -1 : event.key === 'ArrowRight' || event.key === 'ArrowUp' ? 1 : 0;
    if (!direction || disabled) return;
    event.preventDefault();
    onChange(dragSelection(selection, limits, { kind: edge }, selection[edge] + direction * (event.shiftKey ? 1 : 0.1)));
  };

  const percent = (time: number) => `${Math.min(100, Math.max(0, time / total * 100))}%`;
  const handle = (edge: 'start' | 'end') => (
    <div data-edge={edge} role="slider" tabIndex={disabled ? -1 : 0} aria-label={edge === 'start' ? t('soundboard.start') : t('soundboard.end')}
      aria-valuemin={0} aria-valuemax={total} aria-valuenow={selection[edge]}
      aria-valuetext={t('soundboard.selection', { duration: formatNumber(Math.round(selection[edge] * 100) / 100) })}
      onKeyDown={event => nudge(edge, event)} style={{ left: percent(selection[edge]) }}
      className="group/edge absolute inset-y-0 w-4 -ml-2 touch:w-8 touch:-ml-4 z-10 flex items-center justify-center cursor-ew-resize outline-none">
      <span className="absolute inset-y-0 w-0.5 bg-accent-primary" />
      <span className="relative w-2 h-7 rounded-full bg-accent-primary group-hover/edge:bg-accent-primary-hover group-focus-visible/edge:ring-2 group-focus-visible/edge:ring-txt-primary transition-colors" />
    </div>
  );
  const wave = (className: string, clipPath?: string) => (
    <svg aria-hidden="true" viewBox={`0 0 ${bars} 100`} preserveAspectRatio="none" style={{ clipPath }} className={`absolute inset-0 w-full h-full pointer-events-none ${className}`}>
      <path d={path} fill="currentColor" />
    </svg>
  );
  const zoomButton = 'w-8 h-8 touch:w-10 touch:h-10 flex items-center justify-center rounded-lg text-txt-secondary enabled:hover:bg-interactive-hover enabled:hover:text-txt-primary disabled:opacity-40 transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent-primary';

  return (
    <div className="space-y-2">
      <div ref={scroller} className="rounded-xl bg-surface-input overflow-x-auto scrollbar-thin">
        <div className="px-4 pt-3 pb-2" style={{ width: `${zoom * 100}%` }}>
          <div role="group" aria-label={t('soundboard.dragHint')} dir="ltr"
            onPointerDown={onPointerDown} onPointerMove={onPointerMove} onPointerUp={release} onPointerCancel={release}
            className={`relative h-28 desktop:h-44 touch-none select-none ${disabled ? 'opacity-60' : 'cursor-crosshair'}`}>
            {wave('text-txt-tertiary/40')}
            <div style={{ left: percent(start), width: percent(end - start) }} className="absolute inset-y-0 bg-accent-primary/10 cursor-grab active:cursor-grabbing" />
            {wave('text-accent-primary', `inset(0 ${percent(total - end)} 0 ${percent(start)})`)}
            <div ref={playheadRef} aria-hidden="true" className={`absolute inset-y-0 w-0.5 -ml-px bg-txt-primary pointer-events-none ${playing ? '' : 'hidden'}`} />
            {handle('start')}
            {handle('end')}
          </div>
          <div dir="ltr" className="relative h-4 mt-1 text-[11px] leading-4 tabular-nums text-txt-tertiary">
            {ticks.map(time => <span key={time} style={{ left: percent(time) }} className={`absolute ${time > 0 ? '-translate-x-1/2' : ''}`}>{formatDuration(time)}</span>)}
            <span className="absolute right-0">{formatDuration(total)}</span>
          </div>
        </div>
      </div>
      <div className="flex items-center justify-between gap-3">
        <div className="min-w-0 flex-1">{children}</div>
        <div className="flex items-center shrink-0">
          <button type="button" disabled={zoom <= 1} onClick={() => setZoom(zoom / 2)} title={t('soundboard.zoomOut')} aria-label={t('soundboard.zoomOut')} className={zoomButton}><MinusIcon /></button>
          <button type="button" disabled={!canZoomIn} onClick={() => setZoom(zoom * 2)} title={t('soundboard.zoomIn')} aria-label={t('soundboard.zoomIn')} className={zoomButton}><PlusIcon /></button>
        </div>
      </div>
    </div>
  );
}
