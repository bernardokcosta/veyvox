import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import test from 'node:test';

import { forRootElement, forTastes } from './ui-style.mjs';

const postcss = createRequire(new URL('../packages/web/package.json', import.meta.url))('postcss');

const style = readFileSync(new URL('../crates/ui/assets/style.css', import.meta.url), 'utf8');

test('the theme and the kind of window are looked for on any element', () => {
  assert.equal(
    forRootElement(':root[data-theme="light"] .a { }\nhtml[data-x="y"] .b { }'),
    '[data-theme="light"] .a { }\n[data-x="y"] .b { }',
  );
});

test('the fonts of a language are for the root element', () => {
  assert.equal(
    forRootElement(':root:lang(ja) body,\n:root:lang(ja) #root { }'),
    '#root[lang="ja"] { }',
  );
  assert.equal(forRootElement(':root:lang(ja) .a { }'), '[lang="ja"] .a { }');
});

test('names that end in html are left alone', () => {
  assert.equal(forRootElement('.xhtml .a { }'), '.xhtml .a { }');
});

test('a gap of an exact size has a rule', () => {
  assert.match(style, /\.gap-\\\[10px\\\] \{\s+gap: 10px;/);
});

test('less motion is what the root element says, not a question to the browser', () => {
  const sheet = forTastes(postcss.parse(`
@media (prefers-reduced-motion: reduce) { .a, .b { animation: none } }
@media (prefers-reduced-motion: no-preference) {
  @keyframes c { from { opacity: 0 } }
  .c { animation: c 1s }
}
@media (prefers-reduced-transparency: reduce) { .glass { background: red } }`)).toString();

  assert.doesNotMatch(sheet, /@media/);
  assert.match(sheet, /\[data-motion="less"\] \.a, \[data-motion="less"\] \.b \{ animation: none/);
  assert.match(sheet, /#root:not\(\[data-motion="less"\]\) \.c \{/);
  assert.match(sheet, /@keyframes c \{ from \{/);
  assert.match(sheet, /\[data-glass="less"\] \.glass \{/);
});

test('nobody has to be asked by the whole stylesheet', () => {
  assert.doesNotMatch(style, /@media[^{]*prefers-reduced/);
});
