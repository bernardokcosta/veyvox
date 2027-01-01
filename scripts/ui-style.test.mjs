import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import test from 'node:test';

import { forRootElement, forScale, forTastes } from './ui-style.mjs';

const postcss = createRequire(import.meta.url)('postcss');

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

test('sizes of the window are those of the app, which can be larger', () => {
  const sheet = forScale(postcss.parse(':root { --app-vh: calc(1vh / 2) } .a { height: 85vh; width: calc(100vw - 2rem) }'));

  assert.equal(
    sheet.toString(),
    ':root { --app-vh: calc(1vh / 2) } .a { height: calc(85*var(--app-vh)); width: calc(calc(100*var(--app-vw)) - 2rem) }',
  );
});

/** WCAG 2.2, "relative luminance". */
function luminance(channels) {
  const [r, g, b] = channels.map((channel) => {
    const value = channel / 255;
    return value <= 0.04045 ? value / 12.92 : ((value + 0.055) / 1.055) ** 2.4;
  });
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
}

const contrast = (a, b) => (Math.max(a, b) + 0.05) / (Math.min(a, b) + 0.05);

const light = /\[data-theme="light"\] \{([^}]*--bg-base[^}]*)\}/.exec(style)?.[1] ?? '';
const lights = new Map([...light.matchAll(/--([\w-]+):\s*(\d+) (\d+) (\d+);/g)]
  .map(([, name, ...channels]) => [name, luminance(channels.map(Number))]));

test('neighbouring surfaces of the light theme differ, lightest in the conversation', () => {
  const steps = ['bg-bar', 'bg-base', 'bg-channel', 'bg-chat', 'bg-card'].map((name) => lights.get(name));
  steps.slice(1).forEach((step, at) => {
    assert.ok(step > steps[at]);
    assert.ok(contrast(step, steps[at]) >= 1.1);
  });
  assert.ok(contrast(lights.get('bg-elevated'), lights.get('bg-channel')) >= 1.15);
});

test('the name on the bar of the window can be read in the light theme', () => {
  for (const text of ['text-secondary', 'text-tertiary']) {
    assert.ok(contrast(lights.get(text), lights.get('bg-bar')) >= 4.5, text);
  }
});

test('every text of the light theme can be read on every surface', () => {
  const texts = [
    'text-primary', 'text-secondary', 'text-tertiary', 'text-message', 'text-link', 'text-positive', 'text-warning',
    'text-danger', 'accent-mint', 'accent-lavender', 'accent-sky', 'accent-amber', 'accent-rose', 'accent-coral',
  ];
  for (const text of texts) {
    for (const surface of ['bg-base', 'bg-channel', 'bg-members', 'bg-chat', 'bg-card', 'bg-input']) {
      const found = contrast(lights.get(text), lights.get(surface));
      assert.ok(found >= 4.5, `${text} on ${surface}: ${found}`);
    }
  }
});
