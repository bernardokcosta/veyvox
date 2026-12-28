// What a run leaves behind: everything as JSON, and a summary to read.
import fs from 'node:fs';
import path from 'node:path';
import { overRounds, round } from './numbers.mjs';

const RESULTS = path.join(import.meta.dirname, '../results');
/** More than this and the computer that made the load may have been what was measured. */
const BUSY_PERCENT = 85;

/** @param cases `[{ name, rounds: [result, …] }]` */
export function buildReport({ benchmark, environment, settings, cases, limits = [] }) {
  const isBusy = cases.some(({ rounds }) => rounds.some(({ computerBusyPercent }) => computerBusyPercent > BUSY_PERCENT));
  return {
    benchmark,
    at: new Date().toISOString(),
    environment,
    settings,
    limits: isBusy
      ? [`The computer was over ${BUSY_PERCENT} % busy in some rounds: what made the load may have been the limit, not Veyvox.`, ...limits]
      : limits,
    cases: cases.map(({ name, rounds }) => ({ name, summary: overRounds(rounds), rounds })),
  };
}

/** Numbers that are zero when all went well. */
const ZERO = /(^|\.)(failedPercent|missing|doubled|disconnected|notRecovered|peopleNotRecovered|healthyCut|healthyNegotiations)$/;

export function problems({ cases }) {
  return cases.flatMap(({ name, summary }) => Object.entries(summary)
    .filter(([number, { max }]) => ZERO.test(number) && max > 0).map(([number, { max }]) => `${number} is ${max} (${name})`));
}

const row = (cells) => `| ${cells.join(' | ')} |`;
const table = (head, rows) => [row(head), row(head.map(() => '---')), ...rows.map(row)].join('\n');
const facts = (values) => table(['What', 'Value'], Object.entries(values).map(([name, value]) => [name, typeof value === 'object' ? `\`${JSON.stringify(value)}\`` : value]));

/** Where there was one round, there is nothing to say about the spread. */
function tableOf(summary) {
  const numbers = Object.entries(summary);
  return numbers.every(([, { rounds }]) => rounds === 1)
    ? table(['Number', 'Value'], numbers.map(([number, { median }]) => [number, median]))
    : table(['Number', 'Median', 'Smallest', 'Largest', 'Rounds'], numbers.map(([number, { median, min, max, rounds }]) => [number, median, min, max, rounds]));
}

export function toMarkdown(report) {
  return [
    `# ${report.benchmark}`,
    `Taken ${report.at}. Of several rounds, the median, the smallest and the largest are shown.`,
    ...report.cases.flatMap(({ name, summary }) => [`## ${name}`, tableOf(summary)]),
    '## Limits of these numbers',
    report.limits.length ? report.limits.map((limit) => `- ${limit}`).join('\n') : 'None known beyond the environment.',
    '## Settings', facts(report.settings),
    '## Environment', facts(report.environment),
    '',
  ].join('\n\n');
}

/** The medians of two runs beside each other, for the cases that both have. */
export function compareReports(before, after) {
  if (before.benchmark !== after.benchmark) throw new Error(`${before.benchmark} and ${after.benchmark} are different benchmarks`);
  const sections = after.cases.flatMap(({ name, summary }) => {
    const old = before.cases.find((other) => other.name === name);
    if (!old) return [];
    const rows = Object.entries(summary).filter(([number]) => old.summary[number]).map(([number, { median }]) => {
      const was = old.summary[number].median;
      const change = was ? `${round(100 * (median - was) / was, 1)} %` : '';
      return [number, was, median, change];
    });
    return [`## ${name}`, table(['Number', 'Before', 'After', 'Change'], rows)];
  });
  if (sections.length === 0) throw new Error('These runs have no case in common');
  const version = ({ environment }) => environment.commit ?? 'unknown';
  return [`# ${after.benchmark}: ${version(before)} and ${version(after)}`, ...sections, ''].join('\n\n');
}

export function writeReport(report, directory) {
  const target = path.resolve(directory ?? path.join(RESULTS, `${report.at.replace(/[:.]/g, '-')}-${report.benchmark.replace(/\W+/g, '-')}`));
  if (fs.existsSync(target)) throw new Error(`${target} exists already`);
  fs.mkdirSync(target, { recursive: true });
  fs.writeFileSync(path.join(target, 'result.json'), `${JSON.stringify(report, null, 2)}\n`);
  fs.writeFileSync(path.join(target, 'summary.md'), toMarkdown(report));
  return target;
}
