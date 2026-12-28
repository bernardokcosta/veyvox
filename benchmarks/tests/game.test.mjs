import { test } from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { spawnSync } from 'node:child_process';
import { lossPercent, measureRun, pairUp, readFrameTimes, readReceived, summarize } from '../game/presentmon.mjs';

const BENCH = path.join(import.meta.dirname, '../bench.mjs');
const csv = (column, times, application = 'game.exe') => [
  `Application,ProcessID,SwapChainAddress,${column}`, ...times.map((time) => `${application},1,0xA,${time}`),
].join('\r\n');
const run = (fps, lowFps = fps) => ({ fps, lowFps });
const WHOLE = { width: 1920, height: 1080, fps: 60 };
const recording = (summary, direction = 'receive') => JSON.stringify({
  format: 'veyvox-stream-diagnostics', streams: [{ direction, summary, codecs: [{ codec: 'H264' }], rows: [[0]] }],
});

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
  assert.equal(measured.frameMs, 10);
});

test('reports the median and the worst pair of each GPU and codec', () => {
  const pair = (codec, share) => ({ gpu: 'A', codec, baseline: run(100), share: run(share, share / 2), received: WHOLE });
  const [h264, vp9] = summarize([
    pair('h264', 97), pair('vp9', 80), pair('h264', 90), pair('vp9', 85), pair('h264', 98), pair('vp9', 90),
  ]);
  assert.deepEqual([h264.medianLoss, h264.worstLoss, h264.pairsOverTarget, h264.verdict], [3, 10, 1, 'met']);
  assert.deepEqual([vp9.medianLoss, vp9.verdict], [15, 'not met']);
  assert.equal(h264.medianLowLoss, 51.5);
});

test('concludes nothing without knowing that a viewer got the whole picture', () => {
  const pairs = (received) => Array(3).fill({ gpu: 'A', codec: 'h264', baseline: run(100), share: run(99), received });
  const verdict = (received) => summarize(pairs(received))[0].verdict;
  assert.match(verdict(undefined), /inconclusive: no recording/);
  assert.match(verdict({ ...WHOLE, height: 720, width: 1280 }), /inconclusive: a viewer got less/);
  assert.match(verdict({ ...WHOLE, fps: 30 }), /inconclusive: a viewer got less/);
  assert.equal(verdict(WHOLE), 'met');
});

test('reads what a viewer got from a recording of the client', () => {
  const summary = { medianFps: 59.9, medianKbps: 8000, freezes: 0, samplesByResolution: { '1280x720': 2, '1920x1080': 50 } };
  assert.deepEqual(readReceived(recording(summary)), { width: 1920, height: 1080, fps: 59.9, kbps: 8000, freezes: 0, codec: 'H264' });
  assert.throws(() => readReceived(recording(summary, 'send')), /no share that was received/);
  assert.throws(() => readReceived('{}'), /no recording of the client/);
});

test('refuses to conclude from too little', () => {
  const pair = { gpu: 'A', codec: 'h264', baseline: run(100), share: run(99) };
  assert.throws(() => summarize([pair, pair]), /at least 3/);
  assert.throws(() => lossPercent(0, 60), /no frame rate/);
  assert.throws(() => readFrameTimes(''), /no frames/);
  assert.throws(() => readFrameTimes(csv('FrameTime', ['NA'])), /no frames/);
  assert.throws(() => pairUp(['a', 'b', 'c']), /c has no run with a share/);
  assert.throws(() => pairUp([]), /Give pairs/);
});

test('writes a report about real files, and names the one it cannot read', (t) => {
  const directory = fs.mkdtempSync(path.join(os.tmpdir(), 'veyvox-game-'));
  t.after(() => fs.rmSync(directory, { recursive: true, force: true }));
  const file = (name, content) => {
    fs.writeFileSync(path.join(directory, name), content);
    return path.join(directory, name);
  };
  const without = file('without.csv', csv('MsBetweenPresents', Array(200).fill(10)));
  const sharing = file('sharing.csv', csv('MsBetweenPresents', Array(200).fill(12.5)));
  const bench = (...args) => spawnSync(process.execPath, [BENCH, 'game', '--out', path.join(directory, 'report'), ...args], { encoding: 'utf8' });
  const good = bench('--gpu', 'Test GPU', '--codec', 'h264', without, sharing, without, sharing, without, sharing);
  assert.equal(good.status, 0, good.stderr);
  assert.match(good.stdout, /Test GPU, h264: 20 % fewer frames.*inconclusive/);
  assert.match(fs.readFileSync(path.join(directory, 'report/summary.md'), 'utf8'), /\| without\.fps \| 100 \|[\s\S]*\| sharing\.fps \| 80 \|/);
  const bad = bench(without, file('empty.csv', ''));
  assert.equal(bad.status, 1);
  assert.match(bad.stderr, /empty\.csv: has no frames/);
});
