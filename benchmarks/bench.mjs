#!/usr/bin/env node
// Benchmarks of Veyvox, on synthetic data and on this computer only. See README.md.
import fs from 'node:fs';
import { parseArgs } from 'node:util';
import { measureQuality, measureRecovery } from './calls/run.mjs';
import { CHAT_SCENARIOS, measureChat } from './chat/run.mjs';
import { measureDatabase } from './database.mjs';
import { measureGame } from './game/run.mjs';
import { prepareData, readData, removeData } from './lib/data.mjs';
import { describeEnvironment } from './lib/environment.mjs';
import { LISTS, NUMBERS, USAGE, combinations, readNumbers } from './lib/options.mjs';
import { buildReport, compareReports, problems, writeReport } from './lib/report.mjs';

const say = (text) => console.error(text);

/** Measures every case `rounds` times, one after the other: two at once would measure each other. */
async function runCases({ benchmark, cases, rounds, settings, measure, limits }) {
  const measured = [];
  for (const [index, setup] of cases.entries()) {
    const name = Object.entries(setup.shown).map(([key, value]) => `${key} ${value}`).join(', ');
    const results = [];
    for (let round = 1; round <= rounds; round += 1) {
      say(`${benchmark}: ${name} (case ${index + 1} of ${cases.length}, round ${round} of ${rounds})`);
      results.push(await measure(setup));
    }
    measured.push({ name, rounds: results });
  }
  return buildReport({ benchmark, environment: describeEnvironment(), settings, cases: measured, limits });
}

const COMMANDS = {
  async prepare(options) {
    const { people, channels, messages, seed } = readNumbers(options, NUMBERS.prepare);
    const data = await prepareData(options.data, { people, channels, messages, seed });
    say(`${data.people.length} people, ${data.channelIds.length} channels and ${data.messages} messages in ${options.data}`);
  },

  clean(options) {
    say(`${removeData(options.data)} is gone`);
  },

  async database(options) {
    const settings = readNumbers(options, NUMBERS.database);
    const data = readData(options.data);
    const { amount } = data;
    return runCases({
      benchmark: 'database', rounds: settings.rounds, settings: { ...settings, amount },
      cases: [{ shown: { messages: amount.messages } }],
      measure: () => measureDatabase(data, settings),
    });
  },

  async chat(options) {
    const settings = readNumbers(options, NUMBERS.chat);
    const data = readData(options.data);
    const scenarios = (options.scenario ?? CHAT_SCENARIOS.join(',')).split(',');
    const cases = combinations({ scenario: scenarios, ...LISTS.chat(options) });
    return runCases({
      benchmark: 'chat', rounds: settings.rounds, settings: { ...settings, amount: data.amount }, cases,
      measure: ({ shown }) => measureChat(data, { ...settings, ...shown }),
    });
  },

  async calls(options) {
    const settings = readNumbers(options, NUMBERS.calls);
    const data = readData(options.data);
    return runCases({
      benchmark: 'calls', rounds: settings.rounds, settings, cases: combinations(LISTS.calls(options)),
      measure: ({ shown }) => measureQuality(data, { ...settings, ...shown }),
      limits: ['All browsers, the network and the server share one computer.'],
    });
  },

  async recovery(options) {
    const settings = readNumbers(options, NUMBERS.recovery);
    const data = readData(options.data);
    return runCases({
      benchmark: 'recovery', rounds: settings.rounds, settings, cases: combinations(LISTS.calls(options)),
      measure: ({ shown }) => measureRecovery(data, { ...settings, ...shown }),
      limits: ['Times are from the end of the worker until the last person hears everybody again, in steps of 100 ms.'],
    });
  },

  game(options, files) {
    return measureGame(options, files);
  },

  compare(_, files) {
    if (files.length !== 2) throw new Error('Name two result.json: before and after');
    const [before, after] = files.map((file) => JSON.parse(fs.readFileSync(file, 'utf8')));
    console.log(compareReports(before, after));
  },
};

async function main([command, ...args]) {
  if (!Object.hasOwn(COMMANDS, command ?? '')) {
    console.log(USAGE);
    process.exitCode = command === undefined || command === 'help' ? 0 : 1;
    return;
  }
  const names = [...Object.keys(NUMBERS[command] ?? {}), 'data', 'out', 'scenario', 'clients', 'people', 'rooms', 'workers', 'sends', 'loss', 'delay', 'jitter', 'kbps',
    'gpu', 'codec', 'process', 'receiver'];
  const { values, positionals } = parseArgs({
    args, allowPositionals: true, options: { ...Object.fromEntries(names.map((name) => [name, { type: 'string' }])), strict: { type: 'boolean' } },
  });
  if (!values.data && ['prepare', 'clean', 'database', 'chat', 'calls', 'recovery'].includes(command)) throw new Error('Name the directory of the data with --data');
  const report = await COMMANDS[command](values, positionals);
  if (!report) return;
  say(`Written to ${writeReport(report, values.out)}`);
  const wrong = values.strict ? problems(report) : [];
  if (wrong.length > 0) throw new Error(`Something went wrong: ${wrong.join(', ')}`);
}

main(process.argv.slice(2)).catch((error) => {
  console.error(process.env.BENCH_DEBUG ? error : error.message);
  process.exitCode = 1;
});
