/** Shortest clip the server accepts. */
export const MIN_SELECTION = 0.1;

export interface Selection { start: number; end: number }
export interface SelectionLimits { total: number; max: number }

/** Where a drag on the waveform started, which decides what it does. */
export type SelectionGrab =
  | { kind: 'start' | 'end' }
  /** `offset` is how far into the selection it was picked up. */
  | { kind: 'move'; offset: number }
  | { kind: 'new'; anchor: number };

const clamp = (value: number, low: number, high: number) => Math.max(low, Math.min(high, value));
/** The number fields show hundredths, so a drag lands on them. The limits are exact and are applied after. */
const hundredths = (value: number) => Math.round(value * 100) / 100;

export function grabSelection({ start, end }: Selection, { total }: SelectionLimits, time: number, edge?: 'start' | 'end'): SelectionGrab {
  if (edge) return { kind: edge };
  const everything = start <= 0 && end >= total - 1e-9;
  if (!everything && time >= start && time <= end) return { kind: 'move', offset: time - start };
  return { kind: 'new', anchor: clamp(hundredths(time), 0, total) };
}

/** The selection after dragging to `time`. It never leaves the audio nor exceeds the space's limit. */
export function dragSelection(current: Selection, { total, max }: SelectionLimits, grab: SelectionGrab, time: number): Selection {
  const { start, end } = current;
  switch (grab.kind) {
    case 'start':
      return { start: clamp(hundredths(time), Math.max(0, end - max), Math.max(0, end - MIN_SELECTION)), end };
    case 'end':
      return { start, end: clamp(hundredths(time), Math.min(total, start + MIN_SELECTION), Math.min(total, start + max)) };
    case 'move': {
      const length = end - start;
      const moved = clamp(hundredths(time - grab.offset), 0, Math.max(0, total - length));
      return { start: moved, end: Math.min(total, moved + length) };
    }
    case 'new': {
      const to = clamp(hundredths(time), 0, total);
      const next = to >= grab.anchor
        ? { start: grab.anchor, end: Math.min(to, grab.anchor + max) }
        : { start: Math.max(to, grab.anchor - max), end: grab.anchor };
      return next.end - next.start < MIN_SELECTION ? current : next;
    }
  }
}

/** Loudest sample of each of `count` equal slices, over every channel, from 0 to 1. */
export function waveformPeaks(buffer: AudioBuffer, count: number): number[] {
  const channels = Array.from({ length: buffer.numberOfChannels }, (_, index) => buffer.getChannelData(index));
  return Array.from({ length: count }, (_, slice) => {
    let peak = 0;
    for (const data of channels) {
      const from = Math.floor(slice * data.length / count);
      const to = Math.floor((slice + 1) * data.length / count);
      const stride = Math.max(1, Math.floor((to - from) / 100));
      for (let i = from; i < to; i += stride) peak = Math.max(peak, Math.abs(data[i] ?? 0));
    }
    return peak;
  });
}

const TICK_SECONDS = [1, 2, 5, 10, 15, 30, 60, 120, 300, 600, 1800];

/** Times to label under the waveform, `gap` pixels apart or more. The end has its own label. */
export function rulerTicks(total: number, width: number, gap: number): number[] {
  const step = TICK_SECONDS.find(seconds => seconds / total * width >= gap) ?? total;
  const ticks: number[] = [];
  for (let time = 0; time === 0 || time <= total - step * 0.75; time += step) ticks.push(time);
  return ticks;
}
