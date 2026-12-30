import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import test from 'node:test';
import { documents } from './write-terms.mjs';

const ROOT = path.resolve(import.meta.dirname, '..');

test('the terms in the repository are those that the app shows', () => {
  for (const [name, text] of Object.entries(documents())) {
    const written = fs.readFileSync(path.join(ROOT, name), 'utf8').replaceAll('\r\n', '\n');
    assert.equal(written, text, `${name} is old. Run \`pnpm terms\`.`);
  }
});

test('every language says all of the terms', () => {
  const texts = path.join(ROOT, 'crates/locale/texts');
  const read = (language) => JSON.parse(fs.readFileSync(path.join(texts, language, 'legal.json'), 'utf8'));
  const chapters = ({ terms, privacy }) => [...Object.entries(terms), ...Object.entries(privacy)];
  const points = (text) => text.split('\n').filter((line) => line.startsWith('• ')).length;
  const english = chapters(read('en'));

  for (const language of fs.readdirSync(texts)) {
    const translated = Object.fromEntries(chapters(read(language)));
    for (const [name, { title, text }] of english) {
      const other = translated[name];
      assert.equal(other.text.split('\n').length, text.split('\n').length, `${language}: lines of ${name}`);
      assert.equal(points(other.text), points(text), `${language}: points of ${name}`);
      assert.equal(parseInt(other.title, 10), parseInt(title, 10), `${language}: number of ${name}`);
    }
    // The age is the one thing nobody may read differently.
    assert.match(translated.adults.text.replaceAll('१८', '18').replaceAll('١٨', '18'), /18/, `${language}: the age`);
  }
});
