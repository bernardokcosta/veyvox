#!/usr/bin/env node
/**
 * Writes the emojis of the native clients, `crates/ui/assets/emoji.tsv`: those of
 * emoji-mart (MIT) in the order of its picker, and Discord's names for them. Run it after
 * an update of either and commit the result.
 *
 * A line that starts with `#` begins a category. Every other line is one emoji: its name,
 * other names, what it shows, words to find it by, and itself in every skin tone. After
 * `#aliases` come Discord's names, each with its emoji.
 *
 * Usage:
 *   node scripts/ui-emoji.mjs          write it
 *   node scripts/ui-emoji.mjs --check  exit 1 if it is out of date
 */
import { existsSync, readFileSync, writeFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const output = path.join(root, 'crates/ui/assets/emoji.tsv');

/** One line with these fields. */
export function line(fields) {
  if (fields.some((field) => /[\t\n]/.test(field))) {
    throw new Error(`a field has a tab or a line break: ${JSON.stringify(fields)}`);
  }
  return fields.join('\t');
}

export function table(data, discord) {
  const names = new Map();
  for (const [alias, id] of Object.entries(data.aliases)) {
    names.set(id, [...(names.get(id) ?? []), alias]);
  }
  const lines = [];
  for (const category of data.categories) {
    lines.push(`#${category.id}`);
    for (const id of category.emojis) {
      const emoji = data.emojis[id];
      const words = [...emoji.keywords, ...(emoji.emoticons ?? [])];
      const skins = emoji.skins.map((skin) => skin.native);
      lines.push(line([id, (names.get(id) ?? []).join(' '), emoji.name, words.join(' '), skins.join(' ')]));
    }
  }
  lines.push('#aliases');
  for (const [name, native] of Object.entries(discord)) {
    lines.push(line([name, native]));
  }
  return `${lines.join('\n')}\n`;
}

function build() {
  const load = createRequire(path.join(root, 'packages/web/package.json'));
  const source = readFileSync(path.join(root, 'packages/web/src/utils/discordEmojiAliases.ts'), 'utf8');
  const discord = Object.fromEntries(
    [...source.matchAll(/^ {2}"([^"]+)": "([^"]+)",$/gm)].map(([, name, native]) => [name, native]),
  );
  return table(load('@emoji-mart/data'), discord);
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const text = build();
  if (!process.argv.includes('--check')) {
    writeFileSync(output, text);
  } else if (!existsSync(output) || readFileSync(output, 'utf8').replaceAll('\r\n', '\n') !== text) {
    console.error('crates/ui/assets/emoji.tsv is out of date: run node scripts/ui-emoji.mjs');
    process.exit(1);
  }
}
