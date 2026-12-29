#!/usr/bin/env node
/**
 * Writes how each language formats dates, numbers and lists, for `crates/locale`: what the
 * `Intl` of a browser answers, as patterns. Run it to take over a newer Unicode CLDR, and
 * commit both files. The second has answers of `Intl` that a test compares.
 *
 * Usage: node scripts/locale-formats.mjs
 */
import { readdirSync, writeFileSync } from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const languages = readdirSync(path.join(root, 'crates/locale/texts')).sort();

const DATES = {
  time: { hour: 'numeric', minute: '2-digit' },
  dayMonth: { month: 'short', day: 'numeric' },
  dayMonthYear: { month: 'short', day: 'numeric', year: 'numeric' },
  long: { day: 'numeric', month: 'long', year: 'numeric' },
  medium: { dateStyle: 'medium' },
  numeric: { year: 'numeric', month: 'numeric', day: 'numeric' },
  full: { weekday: 'long', year: 'numeric', month: 'long', day: 'numeric' },
  dateTime: { dateStyle: 'medium', timeStyle: 'short' },
};
const RELATIVE = ['year', 'month', 'week', 'day', 'hour', 'minute', 'second'];
const BYTES = ['byte', 'kilobyte', 'megabyte', 'gigabyte', 'terabyte'];
/** Enough numbers to meet every plural form of every language. */
const COUNTS = [0, 1, 2, 3, 5, 11, 21, 100];

// Day and month of one digit, and a year in which both are told apart from the others.
const DAY = Date.UTC(2026, 2, 5, 4, 7);
const digits = (value) => /^\d+$/.test(value);
const text = (parts, name) => parts.map((part) => (part.type === name ? '{n}' : part.value)).join('');

function date(language, options) {
  const format = new Intl.DateTimeFormat(language, { ...options, timeZone: 'UTC' });
  const named = (type, moments) => moments.map((moment) => format.formatToParts(moment).find((part) => part.type === type)?.value);
  const result = {};
  result.pattern = format.formatToParts(DAY).map(({ type, value }) => {
    switch (type) {
      case 'day': return value.length === 2 ? '{dd}' : '{d}';
      case 'month':
        if (digits(value)) return value.length === 2 ? '{MM}' : '{M}';
        result.months = named('month', Array.from({ length: 12 }, (_, month) => Date.UTC(2026, month, 5)));
        return '{month}';
      case 'year': return value === '2026' ? '{y}' : '{buddhist}';
      case 'weekday':
        // 4 January 2026 is a Sunday.
        result.weekdays = named('weekday', Array.from({ length: 7 }, (_, day) => Date.UTC(2026, 0, 4 + day)));
        return '{weekday}';
      case 'hour': {
        const afternoon = format.formatToParts(DAY + 12 * 3600_000).find((part) => part.type === 'hour').value;
        if (afternoon === '16') return value.length === 2 ? '{HH}' : '{H}';
        return value.length === 2 ? '{hh}' : '{h}';
      }
      case 'minute': return '{mm}';
      case 'dayPeriod':
        result.halves = named('dayPeriod', [DAY, DAY + 12 * 3600_000]);
        return '{half}';
      case 'literal': return value;
      default: throw new Error(`${language}: no pattern for ${type}`);
    }
    // `format` writes a plain space for the narrow one that the parts have.
  }).join('').replaceAll('\u202f', ' ');
  return result;
}

function relative(language, unit) {
  const [always, auto] = ['always', 'auto'].map((numeric) => new Intl.RelativeTimeFormat(language, { numeric }));
  const plurals = new Intl.PluralRules(language);
  const result = { words: {}, past: {}, future: {} };
  for (const count of [-2, -1, 0, 1, 2]) {
    if (auto.format(count, unit) !== always.format(count, unit)) result.words[count] = auto.format(count, unit);
  }
  for (const count of COUNTS) {
    const form = plurals.select(count);
    result.future[form] ??= text(always.formatToParts(count, unit), 'integer');
    result.past[form] ??= text(always.formatToParts(-count, unit), 'integer');
  }
  return result;
}

function number(language) {
  const part = (value, type) => new Intl.NumberFormat(language).formatToParts(value).find((it) => it.type === type)?.value ?? '';
  const groups = new Intl.NumberFormat(language).formatToParts(12345678).filter((it) => it.type === 'integer');
  return {
    decimal: part(1.5, 'decimal'),
    group: part(1234567, 'group'),
    // 12,34,567 in India, and 1234 but 12.345 in Spain.
    secondary: groups.at(-2).value.length,
    smallest: part(1234, 'group') ? 4 : 5,
    percent: percent(language),
  };
}

function percent(language) {
  return new Intl.NumberFormat(language, { style: 'percent' }).formatToParts(0.5)
    .map((part) => (part.type === 'integer' ? '{n}' : part.value)).join('');
}

function unit(language, name) {
  const format = new Intl.NumberFormat(language, { style: 'unit', unit: name, unitDisplay: 'short', maximumFractionDigits: 1 });
  const plurals = new Intl.PluralRules(language, { maximumFractionDigits: 1 });
  const pattern = (value) => {
    let seen = false;
    return format.formatToParts(value).map((part) => {
      if (!['integer', 'decimal', 'fraction', 'group'].includes(part.type)) return part.value;
      const first = !seen;
      seen = true;
      return first ? '{n}' : '';
    }).join('');
  };
  const result = {};
  for (const count of COUNTS) result[plurals.select(count)] ??= pattern(count);
  // One and a half has a form of its own in some languages.
  result.fraction = pattern(1.5);
  return result;
}

function list(language) {
  const format = new Intl.ListFormat(language, { style: 'long', type: 'conjunction' });
  const between = (items) => format.formatToParts(items).filter((part) => part.type === 'literal').map((part) => part.value);
  const [first, middle, last] = between(['A', 'B', 'C', 'D']);
  return { two: between(['A', 'B'])[0], first, middle, last };
}

function answers(language) {
  const moments = [Date.UTC(2026, 0, 1, 0, 0), Date.UTC(2025, 11, 31, 23, 59), Date.UTC(2024, 1, 29, 12, 5), Date.UTC(2026, 7, 9, 9, 30), Date.UTC(2026, 10, 21, 13, 0)];
  const numbers = [0, 7, 999, 1234, 12345, 1234567, 123456789];
  const bytes = [[0, 0], [1, 0], [512, 0], [1, 1], [1.5, 1], [2, 2], [23.4, 2], [5, 3], [1023.9, 4]];
  const relatives = [-40, -21, -11, -5, -3, -2, -1, 0, 1, 2, 3, 5, 11, 21];
  return {
    dates: Object.fromEntries(Object.entries(DATES).map(([name, options]) => {
      const format = new Intl.DateTimeFormat(language, { ...options, timeZone: 'UTC' });
      return [name, moments.map((moment) => [moment, format.format(moment)])];
    })),
    numbers: numbers.map((value) => [value, new Intl.NumberFormat(language).format(value)]),
    percents: [0, 50, 150].map((value) => [value, new Intl.NumberFormat(language, { style: 'percent' }).format(value / 100)]),
    bytes: bytes.map(([value, index]) => [Math.round(value * 1024 ** index), new Intl.NumberFormat(language, {
      style: 'unit', unit: BYTES[index], unitDisplay: 'short', maximumFractionDigits: index === 0 ? 0 : 1,
    }).format(value)]),
    milliseconds: [0, 1, 2, 250].map((value) => [value, new Intl.NumberFormat(language, { style: 'unit', unit: 'millisecond', unitDisplay: 'short' }).format(value)]),
    relative: Object.fromEntries(RELATIVE.map((unit) => {
      const format = new Intl.RelativeTimeFormat(language, { numeric: 'auto' });
      return [unit, relatives.map((value) => [value, format.format(value, unit)])];
    })),
    lists: [['A'], ['A', 'B'], ['A', 'B', 'C'], ['A', 'B', 'C', 'D', 'E']].map((items) => [items, new Intl.ListFormat(language).format(items)]),
  };
}

const each = (describe) => `${JSON.stringify(Object.fromEntries(languages.map((language) => [language, describe(language)])), null, 1)}\n`;

writeFileSync(path.join(root, 'crates/locale/formats.json'), each((language) => ({
  dates: Object.fromEntries(Object.entries(DATES).map(([name, options]) => [name, date(language, options)])),
  relative: Object.fromEntries(RELATIVE.map((unit) => [unit, relative(language, unit)])),
  number: number(language),
  bytes: BYTES.map((name) => unit(language, name)),
  millisecond: unit(language, 'millisecond'),
  list: list(language),
})));
writeFileSync(path.join(root, 'crates/locale/tests/fixtures/formats.json'), `${JSON.stringify(Object.fromEntries(languages.map((language) => [language, answers(language)])))}\n`);
