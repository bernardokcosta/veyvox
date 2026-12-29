import assert from 'node:assert/strict';
import { test } from 'node:test';
import { line, table } from './ui-emoji.mjs';

test('every emoji is a line below its category, with all its names and skin tones', () => {
  const data = {
    categories: [{ id: 'people', emojis: ['wave'] }],
    aliases: { hello: 'wave' },
    emojis: { wave: { name: 'Waving Hand', keywords: ['hi'], emoticons: ['o/'], skins: [{ native: '👋' }, { native: '👋🏻' }] } },
  };
  assert.equal(
    table(data, { cross: '✝️' }),
    '#people\nwave\thello\tWaving Hand\thi o/\t👋 👋🏻\n#aliases\ncross\t✝️\n',
  );
});

test('a field that would break the table is refused', () => {
  assert.throws(() => line(['a\tb']), /tab/);
});
