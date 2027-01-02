import assert from 'node:assert/strict';
import path from 'node:path';
import { test } from 'node:test';
import { asked, check, checkPart, flatten, repeated, unused } from './check-i18n.mjs';

const part = (language, english, own, isAllowed) => checkPart(language, 'chat', flatten(english), flatten(own), isAllowed);

test('the texts of every language are in order', () => {
  assert.deepEqual(check(path.resolve(import.meta.dirname, '..')), []);
});

test('a text that a language lacks is shown in English', () => {
  assert.deepEqual(part('pt', { title: 'Hello', more: { hint: 'Bye' } }, { title: 'Olá' }), []);
});

test('a text needs an English one, words, and to be another', () => {
  assert.match(part('pt', { title: 'Hello' }, { old: 'Velho' })[0], /"old" is not in en/);
  assert.match(part('pt', { title: 'Hello' }, { title: ' ' })[0], /"title" is no text/);
  assert.match(part('pt', { title: 'Hello' }, { title: 'Hello' })[0], /the same/);
  assert.deepEqual(part('pt', { title: 'Veyvox' }, { title: 'Veyvox' }, () => true), []);
  assert.deepEqual(part('pt', { title: '{{a}}: {{b}}' }, { title: '{{a}}: {{b}}' }), []);
});

test('placeholders and tags are those of English', () => {
  const english = { greeting: 'Hello <b>{{name}}</b>' };
  assert.match(part('pt', english, { greeting: 'Olá <b>{{nome}}</b>' })[0], /placeholders/);
  assert.match(part('pt', english, { greeting: 'Olá {{name}}' })[0], /tags/);
  assert.deepEqual(part('pt', english, { greeting: '<b>{{name}}</b>, olá' }), []);
});

test('a text about a number has every form of its language', () => {
  const english = { people_one: 'One person', people_other: '{{count}} people' };
  assert.match(part('pl', english, { people_one: 'Osoba', people_other: '{{count}} osoby' })[0], /lacks the forms few, many/);
  assert.match(part('ja', english, { people: '{{count}}人' })[0], /one for every number/);
  assert.deepEqual(part('ja', english, { people_other: '{{count}}人' }), []);
  // The name of an error is one word, whatever it ends with.
  assert.deepEqual(checkPart('pt', 'errors', [['uses_too_few', 'Few']], [['uses_too_few', 'Poucos']]), []);
});

test('a text that no code asks for is found', () => {
  const code = 'get("chat:title"); format!("chat:kind.{kind}"); format!("chat:tone{number}"); const PART: &str = "chat:menu";';
  assert.deepEqual(unused(code, 'chat', ['title', 'kind.one', 'tone1', 'menu.open', 'titles', 'old.title']), ['titles', 'old.title']);
});

test('a name that is there twice is found where it is', () => {
  assert.deepEqual(repeated('{"a": {"x": "x"}, "b": {"x": "a: \\"x\\""}}'), []);
  assert.deepEqual(repeated('{"a": "1", "b": {"c": "", "c": ""}, "a": "2"}'), ['c', 'a']);
});

test('the keys that code asks for are told from classes and words', () => {
  const rust = 'texts.get("chat:title.long"); texts.get("errors:not_found"); class: "chat:grid" "auth: no"';
  assert.deepEqual(asked(rust, ['auth', 'chat', 'errors']), ['chat:title.long', 'errors:not_found']);
});
