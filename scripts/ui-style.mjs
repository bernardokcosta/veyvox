#!/usr/bin/env node
/**
 * Writes the stylesheet of the native clients, `crates/ui/assets/style.css`: the design
 * system in `crates/ui/styles`, with the classes of Tailwind that `crates/ui` uses.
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
const styles = path.join(root, 'crates/ui/styles');
const output = path.join(root, 'crates/ui/assets/style.css');
/** In this order: a later one changes what an earlier one says. */
const sheets = ['base', 'stickers', 'emoji', 'touch', 'motion', 'code', 'films', 'fields', 'settings']
  .map((name) => path.join(styles, `${name}.css`));

/**
 * A page would have the theme, the language and the kind of window on `<html>`. The apps
 * draw no document of their own, so every client writes them on `#root`.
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

/**
 * `vh` and `vw` are those of the window. Where a page makes everything larger they do not fit
 * into it any more, so the ones of the app are used (`--app-vh` in base.css).
 */
export function forScale(sheet) {
  sheet.walkDecls((it) => {
    if (!it.prop.startsWith('--app-')) {
      it.value = it.value.replace(/(?<![\w.])([\d.]+)(vh|vw)\b/g, 'calc($1*var(--app-$2))');
    }
  });
  return sheet;
}

async function build() {
  const load = createRequire(import.meta.url);
  const [postcss, tailwind] = [load('postcss'), load('tailwindcss')];
  const { default: config } = await import(pathToFileURL(path.join(styles, 'tailwind.config.mjs')));
  const [from] = sheets;
  const source = sheets.map((sheet) => readFileSync(sheet, 'utf8')).join('\n');
  const content = [path.join(root, 'crates/ui/src/**/*.rs').replaceAll('\\', '/')];
  const { root: sheet } = await postcss([tailwind({ ...config, content })]).process(source, { from });
  const css = forScale(forTastes(sheet)).toString();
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
