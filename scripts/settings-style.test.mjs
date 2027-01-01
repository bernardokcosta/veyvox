// The pages of the settings, of the settings of a space, a channel and a category and of the friends,
// and the windows that make these or invite somebody, have one look, so nothing in them has one of its own.
import assert from 'node:assert/strict';
import { globSync, readFileSync } from 'node:fs';
import path from 'node:path';
import { test } from 'node:test';

const ROOT = path.resolve(import.meta.dirname, '..');
const PAGES = globSync([
  'crates/ui/src/windows/settings/**/*.rs',
  'crates/ui/src/frame/friends/*.rs',
  'crates/ui/src/windows/space_settings/**/*.rs',
  'crates/ui/src/windows/space_forms/{add_*,create_*,category_settings,channel_settings,invite,join_space,overview,pages,topic,visibility,voice_quality,webhooks}.rs',
  'crates/ui/src/windows/space_parts/{card,choose,pane}.rs',
  'crates/ui/src/windows/permissions/*.rs',
], { cwd: ROOT });

/** Every text in the source that is as long as a list of classes, with where it is. */
const texts = () => PAGES.flatMap((page) => readFileSync(path.join(ROOT, page), 'utf8')
  .split(/\r?\n/)
  .flatMap((line, index) => [...line.matchAll(/"([^"]*)"/g)].map(([, text]) => ({ text, place: `${page}:${index + 1}` }))));
const places = (isWrong) => texts().filter(({ text }) => isWrong(text.split(/\s+/))).map(({ text, place }) => `${place}: ${text}`);

test('there are pages to look at', () => {
  assert.ok(PAGES.length > 30);
});

test('corners have one of the three radii of the settings', () => {
  const allowed = new Set(['rounded-lg', 'rounded-xl', 'rounded-full']);
  assert.deepEqual(places((classes) => classes.some((name) => /^rounded(-|$)/.test(name) && !allowed.has(name))), []);
});

test('a solid button is made with its class', () => {
  const isSolid = (name) => ['bg-accent-primary', 'bg-accent-rose'].includes(name);
  // The bar to save floats, and is as round as everywhere in the app.
  const isBar = (classes) => classes.includes('rounded-full');
  assert.deepEqual(places((classes) => classes.some(isSolid) && classes.some((name) => /^p[xy]-/.test(name)) && !isBar(classes)), []);
});

test('text has the colours for text', () => {
  assert.deepEqual(places((classes) => classes.some((name) => /^text-accent-(?!primary)/.test(name))), []);
});
