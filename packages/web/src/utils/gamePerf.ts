/**
 * What Veyvox itself costs a running game, measured in the real app.
 *
 * A development switch: `localStorage['veyvox-game-perf'] = '1'`, then reload.
 * `'frames'` also counts this page's frames, which makes it draw every one of
 * them: use it to look for dropped frames, not to measure anything else.
 * Without it every call here returns at once and nothing is observed. The
 * numbers stay in the page (`veyvoxGamePerf.report()` in the console); they are
 * never sent anywhere. `scripts/load/game-call.mjs` runs a whole call with it.
 */

const STORAGE_KEY = 'veyvox-game-perf';
const MAX_SAMPLES = 200_000;
const MAX_TASKS = 500;

function readSwitch(): string | null {
  try { return localStorage.getItem(STORAGE_KEY); } catch { return null; }
}

const mode = readSwitch();
export const gamePerfEnabled = mode === '1' || mode === 'frames';

interface Task { at: number; duration: number; causes: string[] }
interface ScriptTiming { invoker?: string; sourceFunctionName?: string; sourceURL?: string; duration: number }
type LongFrame = PerformanceEntry & { blockingDuration?: number; scripts?: ScriptTiming[] };

let startedAt = 0;
let counts = new Map<string, number>();
let samples = new Map<string, number[]>();
let longTasks: Task[] = [];
let longFrames: Task[] = [];
let gameReport: unknown = null;

/** Milliseconds that mean the same in this page and in the game's own page. */
export function sharedNow(): number {
  return performance.timeOrigin + performance.now();
}

/** Counts a render or another repeated piece of work. */
export function countWork(name: string): void {
  if (gamePerfEnabled) counts.set(name, (counts.get(name) ?? 0) + 1);
}

export function recordSample(name: string, value: number): void {
  if (!gamePerfEnabled) return;
  let list = samples.get(name);
  if (!list) samples.set(name, list = []);
  if (list.length < MAX_SAMPLES) list.push(value);
}

/** Runs `work` and records how long it held the main thread. */
export function timeWork<T>(name: string, work: () => T): T {
  if (!gamePerfEnabled) return work();
  const start = performance.now();
  try { return work(); } finally { recordSample(name, performance.now() - start); }
}

export interface SampleSummary { count: number; median: number; p95: number; p99: number; max: number }

export function summarizeSamples(values: readonly number[]): SampleSummary {
  const sorted = [...values].sort((a, b) => a - b);
  const at = (share: number) => Math.round((sorted[Math.min(sorted.length - 1, Math.floor(sorted.length * share))] ?? 0) * 1000) / 1000;
  return { count: sorted.length, median: at(0.5), p95: at(0.95), p99: at(0.99), max: at(1) };
}

function reset(): void {
  startedAt = performance.now();
  counts = new Map();
  samples = new Map();
  longTasks = [];
  longFrames = [];
  gameReport = null;
}

function report() {
  const seconds = (performance.now() - startedAt) / 1000;
  const longest = (tasks: Task[]) => [...tasks].sort((a, b) => b.duration - a.duration).slice(0, 10);
  return {
    seconds,
    perMinute: Object.fromEntries([...counts].map(([name, count]) => [name, Math.round((count * 600) / seconds) / 10])),
    samples: Object.fromEntries([...samples].map(([name, values]) => [name, summarizeSamples(values)])),
    longTasks: { count: longTasks.length, longest: longest(longTasks) },
    longFrames: { count: longFrames.length, longest: longest(longFrames) },
    game: gameReport,
  };
}

function observe(type: string, onEntry: (entry: PerformanceEntry) => void): void {
  try {
    new PerformanceObserver((list) => list.getEntries().forEach(onEntry)).observe({ type, buffered: false });
  } catch {
    // Not every browser has every entry type.
  }
}

if (gamePerfEnabled) {
  reset();
  observe('longtask', (entry) => {
    if (longTasks.length < MAX_TASKS) longTasks.push({ at: entry.startTime, duration: entry.duration, causes: [] });
  });
  observe('long-animation-frame', (entry) => {
    const frame = entry as LongFrame;
    if (longFrames.length >= MAX_TASKS) return;
    longFrames.push({
      at: frame.startTime,
      duration: frame.duration,
      causes: (frame.scripts ?? []).map((script) =>
        `${Math.round(script.duration)} ms ${script.invoker ?? ''} ${script.sourceFunctionName ?? ''} ${script.sourceURL?.split('/').at(-1) ?? ''}`.trim()),
    });
  });
  let lastFrame = 0;
  const onFrame = (now: number) => {
    if (lastFrame) recordSample('frameGap', now - lastFrame);
    lastFrame = now;
    requestAnimationFrame(onFrame);
  };
  if (mode === 'frames') requestAnimationFrame(onFrame);
  window.addEventListener('message', (event: MessageEvent<{ type?: unknown; report?: unknown } | null>) => {
    if (event.data?.type === 'game:perf_report') gameReport = event.data.report;
  });
  (window as unknown as Record<string, unknown>).veyvoxGamePerf = { reset, report };
}
