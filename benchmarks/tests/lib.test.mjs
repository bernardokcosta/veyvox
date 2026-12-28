import { test } from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { copyData, prepareData, readData, removeData } from '../lib/data.mjs';
import { flatten, median, overRounds, percentile, summary } from '../lib/numbers.mjs';
import { LISTS, NUMBERS, combinations, readNumbers } from '../lib/options.mjs';
import { readProc, used } from '../lib/processes.mjs';
import { buildReport, compareReports, problems, toMarkdown, writeReport } from '../lib/report.mjs';
import { mediaProgram, serverProgram } from '../lib/programs.mjs';
import { readMetrics } from '../lib/server.mjs';

const AMOUNT = { people: 2, channels: 1, messages: 0, seed: 1 };
const PEOPLE = [{ id: '1', token: 'secret of one' }, { id: '2', token: 'secret of two' }];

function temporary(t) {
  const directory = fs.mkdtempSync(path.join(os.tmpdir(), 'veyvox-benchmark-test-'));
  t.after(() => fs.rmSync(directory, { recursive: true, force: true }));
  return directory;
}

/** Does what the helper does: makes the directory and says who is in it. */
async function fakeHelper([, directory]) {
  fs.mkdirSync(directory);
  fs.writeFileSync(path.join(directory, 'veyvox.db'), 'data');
  return { people: PEOPLE, channelIds: ['3'], voiceChannelIds: [], spaceId: '4', messages: 0 };
}

test('makes data only in a directory that is not there yet', async (t) => {
  const directory = temporary(t);
  await assert.rejects(prepareData(directory, AMOUNT, fakeHelper), /exists already/);
  await prepareData(path.join(directory, 'new'), AMOUNT, fakeHelper);
  const data = readData(path.join(directory, 'new'));
  assert.deepEqual(data.people, PEOPLE);
  assert.equal(data.secret.length, 64);
});

test('neither reads nor removes a directory it did not make', (t) => {
  const directory = temporary(t);
  fs.writeFileSync(path.join(directory, 'veyvox.db'), 'of somebody');
  assert.throws(() => readData(directory), /was not made by/);
  assert.throws(() => removeData(directory), /was not made by/);
  fs.writeFileSync(path.join(directory, 'benchmark.json'), '{}');
  assert.throws(() => removeData(directory), /not from the benchmarks/);
  assert.equal(fs.readFileSync(path.join(directory, 'veyvox.db'), 'utf8'), 'of somebody');
});

test('runs on a copy, so that the data stays as it was made', async (t) => {
  const directory = path.join(temporary(t), 'data');
  await prepareData(directory, AMOUNT, fakeHelper);
  const copy = copyData(readData(directory));
  fs.writeFileSync(path.join(copy.directory, 'veyvox.db'), 'changed');
  assert.equal(fs.existsSync(path.join(copy.directory, 'benchmark.json')), false);
  await copy.remove();
  assert.equal(fs.existsSync(copy.directory), false);
  assert.equal(fs.readFileSync(path.join(directory, 'veyvox.db'), 'utf8'), 'data');
  removeData(directory);
  assert.equal(fs.existsSync(directory), false);
});

test('finds programs that were named from where somebody is, wherever they are started', (t) => {
  const directory = temporary(t);
  const name = process.platform === 'win32' ? 'veyvox.exe' : 'veyvox';
  fs.writeFileSync(path.join(directory, name), '');
  const before = process.cwd();
  t.after(() => {
    process.chdir(before);
    delete process.env.BENCH_PROGRAMS;
    delete process.env.MEDIA_PROGRAM;
  });
  process.chdir(path.dirname(directory));
  process.env.BENCH_PROGRAMS = path.basename(directory);
  process.env.MEDIA_PROGRAM = 'media';
  assert.ok(path.isAbsolute(serverProgram()));
  assert.ok(path.isAbsolute(mediaProgram()));
  process.env.BENCH_PROGRAMS = 'nowhere';
  assert.throws(() => serverProgram(), /is not there. Build it/);
});

test('finds the middle and the slow end of numbers', () => {
  assert.equal(median([3, 1, 2]), 2);
  assert.equal(median([4, 1, 2, 3]), 2.5);
  assert.equal(median([]), null);
  const hundred = Array.from({ length: 100 }, (_, index) => 100 - index);
  assert.deepEqual([50, 95, 99, 100].map((percent) => percentile(hundred, percent)), [50, 95, 99, 100]);
  assert.deepEqual(summary([]), { count: 0, p50: null, p95: null, p99: null, max: null });
});

test('takes the median and the range over the rounds, also of numbers that some lack', () => {
  assert.deepEqual(flatten({ a: { b: 1 }, c: true, d: null, e: 'text' }), { 'a.b': 1, c: 1 });
  const numbers = overRounds([{ time: { p95: 10 } }, { time: { p95: 30 } }, { time: { p95: 20 }, extra: 1 }]);
  assert.deepEqual(numbers['time.p95'], { median: 20, min: 10, max: 30, rounds: 3 });
  assert.equal(numbers.extra.rounds, 1);
});

const reportOf = (value, busy = 10) => buildReport({
  benchmark: 'test', environment: { commit: `commit${value}` }, settings: { rounds: 1 },
  cases: [{ name: 'one', rounds: [{ value, computerBusyPercent: busy }] }],
});

test('says so when the computer itself may have been the limit', () => {
  assert.deepEqual(reportOf(1).limits, []);
  assert.match(toMarkdown(reportOf(1, 99)), /computer was over 85 % busy/);
});

test('shows a spread only where there were several rounds', () => {
  const text = (...values) => toMarkdown(buildReport({ benchmark: 'test', environment: {}, settings: {}, cases: [{ name: 'one', rounds: values.map((value) => ({ value })) }] }));
  assert.match(text(5), /\| Number \| Value \|[\s\S]*\| value \| 5 \|\n/);
  assert.match(text(5, 1, 9), /\| value \| 5 \| 1 \| 9 \| 3 \|/);
});

test('compares the cases that two runs share', () => {
  assert.match(compareReports(reportOf(10), reportOf(15)), /commit10 and commit15[\s\S]*\| value \| 10 \| 15 \| 50 % \|/);
  assert.throws(() => compareReports(reportOf(1), { ...reportOf(1), benchmark: 'other' }), /different benchmarks/);
  assert.throws(() => compareReports({ ...reportOf(1), cases: [] }, reportOf(1)), /no case in common/);
});

test('finds what went wrong in any round', () => {
  const report = (missing) => buildReport({ benchmark: 'test', environment: {}, settings: {}, cases: [{ name: 'one', rounds: [{ missing: 0 }, { missing, sent: 5 }] }] });
  assert.deepEqual(problems(report(0)), []);
  assert.deepEqual(problems(report(2)), ['missing is 2 (one)']);
});

test('writes a result once, and never over another', (t) => {
  const directory = path.join(temporary(t), 'result');
  writeReport(reportOf(1), directory);
  assert.equal(JSON.parse(fs.readFileSync(path.join(directory, 'result.json'), 'utf8')).cases[0].summary.value.median, 1);
  assert.throws(() => writeReport(reportOf(2), directory), /exists already/);
});

test('makes a case of each combination', () => {
  const cases = combinations(LISTS.calls({ people: '2,5', loss: '0,3', sends: 'voice' }));
  assert.equal(cases.length, 4);
  assert.deepEqual(cases[1].shown, { people: 2, rooms: 1, workers: 1, sends: 'voice', loss: 3, delay: 0, jitter: 0, kbps: 0 });
});

test('refuses options that make no sense', () => {
  assert.deepEqual(readNumbers({ rounds: '2' }, NUMBERS.calls), { warmup: 60, seconds: 300, rounds: 2, port: 50_000 });
  for (const wrong of ['', 'many', '0', '-1']) assert.throws(() => readNumbers({ rounds: wrong }, NUMBERS.calls), /--rounds must be a number from 1 on/);
  assert.throws(() => LISTS.calls({ people: '1' }), /--people must be a number from 2 on/);
  assert.throws(() => LISTS.calls({ sends: 'smell' }), /--sends knows/);
});

test('reads what a program used from Linux', () => {
  const stat = '42 (a (strange) name) S 1 42 42 0 -1 4194304 100 0 0 0 250 50 0 0 20 0 3 0 100 1000 200';
  const before = readProc(stat, 'VmRSS:	    2048 kB');
  assert.deepEqual(before, { cpuSeconds: 3, memoryMiB: 2 });
  assert.deepEqual(used(before, { cpuSeconds: 8, memoryMiB: 3 }, 10), { cores: 0.5, memoryMiB: 3 });
});

test('reads the metrics of the server', () => {
  assert.deepEqual(readMetrics('# HELP a text\na_total 3\nb{c="d e"} 0.5\n'), { a_total: 3, 'b{c="d e"}': 0.5 });
});
