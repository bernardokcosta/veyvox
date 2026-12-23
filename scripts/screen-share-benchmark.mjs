#!/usr/bin/env node
/**
 * What sharing the screen costs a game, from PresentMon captures of the same
 * scene with and without a share. The procedure is in docs/systems/voice.md
 * ("Benchmark procedure"). Reads local files only.
 *
 * Usage:
 *   node scripts/screen-share-benchmark.mjs --gpu "RTX 3060" --codec h264 \
 *     [--process game.exe] base1.csv share1.csv base2.csv share2.csv base3.csv share3.csv
 *
 * Files come in pairs, the run without a share first. `--gpu` and `--codec`
 * label the pairs after them, so one command can compare several setups.
 */
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

export const MINIMUM_PAIRS = 3;
export const TARGET_LOSS_PERCENT = 5;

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

/** Average FPS, and the average FPS of the slowest 1% of the frames. */
export function measureRun(frameTimes) {
  const average = (times) => (1000 * times.length) / times.reduce((total, value) => total + value, 0);
  const slowest = [...frameTimes].sort((a, b) => b - a).slice(0, Math.max(1, Math.ceil(frameTimes.length / 100)));
  return { fps: average(frameTimes), lowFps: average(slowest) };
}

export function lossPercent(without, withShare) {
  if (!Number.isFinite(without) || without <= 0) throw new Error('The run without a share has no frame rate to compare with');
  return (100 * (without - withShare)) / without;
}

export function median(values) {
  const sorted = [...values].sort((a, b) => a - b);
  const middle = Math.floor(sorted.length / 2);
  return sorted.length % 2 ? sorted[middle] : (sorted[middle - 1] + sorted[middle]) / 2;
}

/** `pairs`: `{ gpu, codec, baseline, share }`, the last two as `measureRun` returns them. */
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
    const runs = group.map(({ baseline, share }) => ({
      baseline, share,
      loss: lossPercent(baseline.fps, share.fps),
      lowLoss: lossPercent(baseline.lowFps, share.lowFps),
    }));
    const medianLoss = median(runs.map((run) => run.loss));
    return {
      gpu, codec, runs, medianLoss,
      worstLoss: Math.max(...runs.map((run) => run.loss)),
      medianLowLoss: median(runs.map((run) => run.lowLoss)),
      worstLowLoss: Math.max(...runs.map((run) => run.lowLoss)),
      withinTarget: medianLoss < TARGET_LOSS_PERCENT,
    };
  });
}

export function parseArguments(args) {
  const labels = { gpu: 'unspecified GPU', codec: 'unspecified codec' };
  const pairs = [];
  let processName;
  let baseline;
  for (let index = 0; index < args.length; index += 1) {
    const argument = args[index];
    if (['--gpu', '--codec', '--process'].includes(argument)) {
      const value = args[index += 1];
      if (!value || value.startsWith('--')) throw new Error(`${argument} needs a value`);
      if (baseline) throw new Error(`${argument} splits a pair: ${baseline} has no run with a share`);
      if (argument === '--process') processName = value;
      else labels[argument.slice(2)] = value;
    } else if (argument.startsWith('--')) {
      throw new Error(`Unknown argument: ${argument}`);
    } else if (baseline) {
      pairs.push({ ...labels, baseline, share: argument });
      baseline = undefined;
    } else {
      baseline = argument;
    }
  }
  if (baseline) throw new Error(`${baseline} has no run with a share`);
  if (pairs.length === 0) throw new Error('Give pairs of PresentMon CSV files: without a share, then with it');
  return { pairs, processName };
}

export function formatReport(groups) {
  const fps = (value) => value.toFixed(1);
  const percent = (value) => `${value.toFixed(1)}%`;
  return groups.map((group) => [
    `${group.gpu} / ${group.codec}`,
    ...group.runs.map((run, index) => `  pair ${index + 1}: ${fps(run.baseline.fps)} -> ${fps(run.share.fps)} FPS (loss ${percent(run.loss)}), `
      + `slowest 1%: ${fps(run.baseline.lowFps)} -> ${fps(run.share.lowFps)} FPS (loss ${percent(run.lowLoss)})`),
    `  average FPS loss: median ${percent(group.medianLoss)}, worst ${percent(group.worstLoss)}`,
    `  slowest 1% loss: median ${percent(group.medianLowLoss)}, worst ${percent(group.worstLowLoss)}`,
    `  target (median under ${TARGET_LOSS_PERCENT}%): ${group.withinTarget ? 'met' : 'not met'}`,
  ].join('\n')).join('\n\n');
}

function main(args) {
  const { pairs, processName } = parseArguments(args);
  const measure = (file) => {
    try {
      return measureRun(readFrameTimes(fs.readFileSync(file, 'utf8'), processName));
    } catch (error) {
      throw new Error(`${file}: ${error.message}`, { cause: error });
    }
  };
  console.log(formatReport(summarize(pairs.map((pair) => ({ ...pair, baseline: measure(pair.baseline), share: measure(pair.share) })))));
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  try {
    main(process.argv.slice(2));
  } catch (error) {
    console.error(error.message);
    process.exitCode = 1;
  }
}
