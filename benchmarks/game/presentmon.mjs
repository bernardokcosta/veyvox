// What sharing the screen costs a game, from PresentMon captures of the same scene with and
// without a share, and from what the client of a viewer recorded meanwhile.
import { median, round } from '../lib/numbers.mjs';

export const MINIMUM_PAIRS = 3;
export const TARGET_LOSS_PERCENT = 5;
/** What a viewer has to get, or the game was spared by sharing less. */
export const TARGET_PICTURE = { width: 1920, height: 1080, framesPerSecond: 57 };

/** PresentMon renamed this column between releases; lower-cased for comparison. */
const FRAME_TIME_COLUMNS = ['msbetweenpresents', 'frametime'];

function splitCsvLine(line) {
  if (!line.includes('"')) return line.split(',');
  return [...line.matchAll(/(?:^|,)(?:"((?:[^"]|"")*)"|([^,]*))/g)]
    .map((match) => match[1]?.replaceAll('""', '"') ?? match[2]);
}

/** Frame times in milliseconds of one game, from one PresentMon CSV. */
export function readFrameTimes(text, processName) {
  const lines = text.replace(/^\uFEFF/, '').split(/\r?\n/).filter((line) => line.trim() !== '');
  if (lines.length < 2) throw new Error('has no frames');
  const header = splitCsvLine(lines[0]).map((name) => name.trim().toLowerCase());
  const timeIndex = FRAME_TIME_COLUMNS.map((name) => header.indexOf(name)).find((index) => index >= 0);
  if (timeIndex === undefined) throw new Error('has no MsBetweenPresents or FrameTime column');
  const applicationIndex = header.indexOf('application');
  const swapChainIndex = header.indexOf('swapchainaddress');

  /** application -> swap chain -> frame times */
  const applications = new Map();
  for (const line of lines.slice(1)) {
    const cells = splitCsvLine(line);
    const application = (applicationIndex < 0 ? '' : cells[applicationIndex] ?? '').toLowerCase();
    if (processName && applicationIndex >= 0 && application !== processName.toLowerCase()) continue;
    // The first frame of a capture has no previous one: written as 0 or NA.
    const milliseconds = Number(cells[timeIndex]);
    if (!Number.isFinite(milliseconds) || milliseconds <= 0) continue;
    const chains = applications.get(application) ?? new Map();
    applications.set(application, chains);
    const chain = swapChainIndex < 0 ? '' : cells[swapChainIndex];
    if (!chains.has(chain)) chains.set(chain, []);
    chains.get(chain).push(milliseconds);
  }
  if (applications.size === 0) throw new Error(processName ? `has no frames of ${processName}` : 'has no frames');
  if (applications.size > 1) throw new Error(`holds several programs, choose one with --process: ${[...applications.keys()].join(', ')}`);
  // An overlay or launcher window presents on a swap chain of its own.
  return [...applications.values().next().value.values()].reduce((longest, chain) => (chain.length > longest.length ? chain : longest));
}

/** Average FPS, the average FPS of the slowest 1% of the frames, and the time of one frame. */
export function measureRun(frameTimes) {
  const average = (times) => (1000 * times.length) / times.reduce((total, value) => total + value, 0);
  const slowest = [...frameTimes].sort((a, b) => b - a).slice(0, Math.max(1, Math.ceil(frameTimes.length / 100)));
  return { fps: average(frameTimes), lowFps: average(slowest), frameMs: median(frameTimes) };
}

export function lossPercent(without, withShare) {
  if (!Number.isFinite(without) || without <= 0) throw new Error('The run without a share has no frame rate to compare with');
  return (100 * (without - withShare)) / without;
}

/**
 * What a viewer got, from the JSON that "Stats recording" in the connection window of the
 * client copies.
 */
export function readReceived(text) {
  const recording = JSON.parse(text);
  if (recording.format !== 'veyvox-stream-diagnostics') throw new Error('is no recording of the client');
  const share = recording.streams.filter(({ direction }) => direction === 'receive')
    .sort((a, b) => b.rows.length - a.rows.length)[0];
  if (!share) throw new Error('holds no share that was received');
  const [size] = Object.entries(share.summary.samplesByResolution).sort(([, a], [, b]) => b - a)[0] ?? ['0x0'];
  const [width, height] = size.split('x').map(Number);
  return { width, height, fps: share.summary.medianFps ?? 0, kbps: share.summary.medianKbps, freezes: share.summary.freezes, codec: share.codecs.at(-1)?.codec ?? null };
}

const isWhole = (received) => received.width >= TARGET_PICTURE.width && received.height >= TARGET_PICTURE.height && received.fps >= TARGET_PICTURE.framesPerSecond;

/** The verdict needs both sides: a cheap share that arrives reduced proves nothing. */
function verdictOf(runs, medianLoss) {
  if (runs.some(({ received }) => !received)) return 'inconclusive: no recording of what a viewer got';
  if (!runs.every(({ received }) => isWhole(received))) return 'inconclusive: a viewer got less than 1920x1080 at 60 FPS';
  return medianLoss < TARGET_LOSS_PERCENT ? 'met' : 'not met';
}

/**
 * `pairs`: `{ gpu, codec, baseline, share }`, the last two as `measureRun` returns them, and
 * `received` as `readReceived` does.
 */
export function summarize(pairs) {
  const groups = new Map();
  for (const pair of pairs) {
    const key = JSON.stringify([pair.gpu, pair.codec]);
    if (!groups.has(key)) groups.set(key, []);
    groups.get(key).push(pair);
  }
  return [...groups.values()].map((group) => {
    const { gpu, codec } = group[0];
    if (group.length < MINIMUM_PAIRS) {
      throw new Error(`${gpu} / ${codec} has ${group.length} pair(s); at least ${MINIMUM_PAIRS} are needed`);
    }
    const runs = group.map(({ baseline, share, received = null }) => ({
      baseline, share, received,
      loss: lossPercent(baseline.fps, share.fps),
      lowLoss: lossPercent(baseline.lowFps, share.lowFps),
    }));
    const medianLoss = median(runs.map((run) => run.loss));
    return {
      gpu, codec, runs, medianLoss,
      worstLoss: Math.max(...runs.map((run) => run.loss)),
      medianLowLoss: median(runs.map((run) => run.lowLoss)),
      worstLowLoss: Math.max(...runs.map((run) => run.lowLoss)),
      pairsOverTarget: runs.filter((run) => run.loss >= TARGET_LOSS_PERCENT).length,
      verdict: verdictOf(runs, medianLoss),
    };
  });
}

/** Files in the order of the captures: without a share, with it, without, with. */
export function pairUp(files) {
  if (files.length === 0) throw new Error('Give pairs of PresentMon CSV files: without a share, then with it');
  if (files.length % 2) throw new Error(`${files.at(-1)} has no run with a share`);
  return Array.from({ length: files.length / 2 }, (_, index) => ({ baseline: files[2 * index], share: files[2 * index + 1] }));
}

/** One pair as a result of the report. */
export const describePair = ({ baseline, share, received, loss, lowLoss }) => ({
  without: { fps: round(baseline.fps), slowestFps: round(baseline.lowFps), frameMs: round(baseline.frameMs) },
  sharing: { fps: round(share.fps), slowestFps: round(share.lowFps), frameMs: round(share.frameMs) },
  lossPercent: round(loss),
  slowestLossPercent: round(lowLoss),
  received,
});
