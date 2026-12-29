#!/usr/bin/env node
/**
 * Writes the stylesheet of the native clients, `crates/ui/assets/style.css`: the design
 * system of the web client and `crates/ui/styles`, with the classes that `crates/ui` uses.
 * Run it after a change to any of them and commit the result.
 *
 * Usage:
 *   node scripts/ui-style.mjs          write it
 *   node scripts/ui-style.mjs --check  exit 1 if it is out of date
 */
import { existsSync, readFileSync, writeFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import path from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const web = path.join(root, 'packages/web');
const output = path.join(root, 'crates/ui/assets/style.css');
const sheets = [
  path.join(web, 'src/styles/globals.css'),
  path.join(web, 'src/components/chat/stickers.css'),
  path.join(root, 'crates/ui/styles/emoji.css'),
  path.join(root, 'crates/ui/styles/touch.css'),
  path.join(root, 'crates/ui/styles/motion.css'),
  path.join(root, 'crates/ui/styles/code.css'),
  path.join(root, 'crates/ui/styles/films.css'),
  path.join(root, 'crates/ui/styles/fields.css'),
];

/**
 * The web client writes the theme, the language and the kind of window on `<html>`. The
 * clients in Rust draw no document of their own, so they write them on `#root`.
 */
export function forRootElement(css) {
  return css
    .replace(/:root:lang\((\w+)\) body,\s*:root:lang\(\1\) #root/g, '#root[lang="$1"]')
    .replace(/:root:lang\((\w+)\)/g, '[lang="$1"]')
    .replace(/(?::root|\bhtml)(?=\[data-)/g, '');
}

/** What somebody can want less of, and the attribute of `#root` that says so. */
const TASTES = [
  { asks: /prefers-reduced-motion:\s*(\S+?)\s*\)/, attribute: 'data-motion' },
  { asks: /prefers-reduced-transparency:\s*(\S+?)\s*\)/, attribute: 'data-glass' },
];

/**
 * Only a browser can ask in a stylesheet what somebody told their system. So these rules
 * look for an attribute that the clients write on `#root`.
 */
export function forTastes(sheet) {
  sheet.walkAtRules('media', (media) => {
    for (const { asks, attribute } of TASTES) {
      const [, answer] = asks.exec(media.params) ?? [];
      if (!answer) {
        continue;
      }
      const wanted = `[${attribute}="less"]`;
      const root = answer === 'reduce' ? wanted : `#root:not(${wanted})`;
      media.walkRules((rule) => {
        // The steps of an animation have no place on the page.
        if (rule.parent.type !== 'atrule' || !rule.parent.name.endsWith('keyframes')) {
          rule.selectors = rule.selectors.map((selector) => `${root} ${selector}`);
        }
      });
      media.replaceWith(media.nodes);
      return;
    }
  });
  return sheet;
}

async function build() {
  const load = createRequire(path.join(web, 'package.json'));
  const [postcss, tailwind] = [load('postcss'), load('tailwindcss')];
  const { default: config } = await import(pathToFileURL(path.join(web, 'tailwind.config.js')));
  const [from] = sheets;
  const source = sheets.map((sheet) => readFileSync(sheet, 'utf8')).join('\n');
  const content = [path.join(root, 'crates/ui/src/**/*.rs').replaceAll('\\', '/')];
  const { root: sheet } = await postcss([tailwind({ ...config, content })]).process(source, { from });
  const css = forTastes(sheet).toString();
  return `/* Written by scripts/ui-style.mjs. */\n${forRootElement(css.replaceAll('\r\n', '\n')).trimEnd()}\n`;
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const css = await build();
  if (!process.argv.includes('--check')) {
    writeFileSync(output, css);
  } else if (!existsSync(output) || readFileSync(output, 'utf8').replaceAll('\r\n', '\n') !== css) {
    console.error('crates/ui/assets/style.css is out of date: run `pnpm style` and commit it.');
    process.exitCode = 1;
  }
}
