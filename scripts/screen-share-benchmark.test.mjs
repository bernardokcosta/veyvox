import { test } from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { spawnSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';
import { lossPercent, measureRun, parseArguments, readFrameTimes, summarize } from './screen-share-benchmark.mjs';

const SCRIPT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), 'screen-share-benchmark.mjs');
const csv = (column, times, application = 'game.exe') => [
  `Application,ProcessID,SwapChainAddress,${column}`, ...times.map((time) => `${application},1,0xA,${time}`),
].join('\r\n');
const run = (fps, lowFps = fps) => ({ fps, lowFps });

test('reads the frame time column of either PresentMon generation', () => {
  assert.deepEqual(readFrameTimes(`\uFEFF${csv('msBetweenPresents', [0, 10, 20])}\r\n`), [10, 20]);
  assert.deepEqual(readFrameTimes(csv('FrameTime', ['NA', 16.5])), [16.5]);
  assert.throws(() => readFrameTimes(csv('CPUBusy', [1])), /no MsBetweenPresents or FrameTime/);
});

test('measures one game, on the swap chain it renders to', () => {
  const mixed = [csv('MsBetweenPresents', [10, 10, 10]), 'game.exe,1,0xB,500', '"dwm, helper.exe",2,0xC,7'].join('\n');
  assert.throws(() => readFrameTimes(mixed), /several programs.*--process: game\.exe, dwm, helper\.exe/);
  assert.deepEqual(readFrameTimes(mixed, 'Game.exe'), [10, 10, 10]);
  assert.throws(() => readFrameTimes(mixed, 'other.exe'), /no frames of other\.exe/);
});

test('weighs frames by time and averages the slowest 1%', () => {
  const measured = measureRun([...Array(198).fill(10), 40, 60]);
  assert.equal(measured.fps, 200_000 / 2080);
  assert.equal(measured.lowFps, 20);
});

test('reports the median and the worst pair of each GPU and codec', () => {
  const pair = (codec, share) => ({ gpu: 'A', codec, baseline: run(100), share: run(share, share / 2) });
  const [h264, vp9] = summarize([
    pair('h264', 97), pair('vp9', 80), pair('h264', 90), pair('vp9', 85), pair('h264', 98), pair('vp9', 90),
  ]);
  assert.deepEqual([h264.medianLoss, h264.worstLoss, h264.withinTarget], [3, 10, true]);
  assert.deepEqual([vp9.medianLoss, vp9.withinTarget], [15, false]);
  assert.equal(h264.medianLowLoss, 51.5);
});

test('refuses to conclude from too little', () => {
  const pair = { gpu: 'A', codec: 'h264', baseline: run(100), share: run(99) };
  assert.throws(() => summarize([pair, pair]), /at least 3/);
  assert.throws(() => lossPercent(0, 60), /no frame rate/);
  assert.throws(() => readFrameTimes(''), /no frames/);
  assert.throws(() => readFrameTimes(csv('FrameTime', ['NA'])), /no frames/);
});

test('labels the pairs that follow and rejects an incomplete one', () => {
  assert.deepEqual(parseArguments(['--gpu', 'A', '--codec', 'h264', 'a', 'b', '--codec', 'vp9', 'c', 'd']).pairs, [
    { gpu: 'A', codec: 'h264', baseline: 'a', share: 'b' }, { gpu: 'A', codec: 'vp9', baseline: 'c', share: 'd' },
  ]);
  assert.throws(() => parseArguments(['a', 'b', 'c']), /c has no run with a share/);
  assert.throws(() => parseArguments(['--gpu', '--codec', 'x']), /--gpu needs a value/);
});

test('prints a report for real files, and names the one it cannot read', (t) => {
  const directory = fs.mkdtempSync(path.join(os.tmpdir(), 'veyvox-share-benchmark-'));
  t.after(() => fs.rmSync(directory, { recursive: true, force: true }));
  const file = (name, content) => {
    fs.writeFileSync(path.join(directory, name), content);
    return path.join(directory, name);
  };
  const base = file('base.csv', csv('MsBetweenPresents', Array(200).fill(10)));
  const share = file('share.csv', csv('MsBetweenPresents', Array(200).fill(12.5)));
  const cli = (...args) => spawnSync(process.execPath, [SCRIPT, ...args], { encoding: 'utf8' });
  const good = cli('--gpu', 'Test GPU', '--codec', 'h264', base, share, base, share, base, share);
  assert.equal(good.status, 0, good.stderr);
  assert.match(good.stdout, /Test GPU \/ h264[\s\S]*100\.0 -> 80\.0 FPS \(loss 20\.0%\)[\s\S]*median 20\.0%, worst 20\.0%[\s\S]*not met/);
  const bad = cli(base, file('empty.csv', ''));
  assert.equal(bad.status, 1);
  assert.match(bad.stderr, /empty\.csv: has no frames/);
});
