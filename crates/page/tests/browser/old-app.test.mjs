// The apps of before 1.19, which show the page of their server: this one, once it is updated.
import assert from 'node:assert/strict';
import { after, before, test } from 'node:test';
import { until } from './cdp.mjs';
import { openPerson } from './person.mjs';
import { ask, openStand } from './stand.mjs';

const ACCOUNT = { username: 'alice', password: 'a password for a test' };

let stand;
const people = [];

before(async () => {
  stand = await openStand();
  await ask(stand.origin, '/auth/register', { method: 'POST', body: { ...ACCOUNT, acceptedTerms: { veyvox: 1 } } });
});
after(async () => {
  await Promise.all(people.map((person) => person.close()));
  await stand?.close();
});

async function signIn(name, options) {
  const person = await openPerson(name, stand.directory, `${stand.line.origin}/login`, options);
  people.push(person);
  await person.agree();
  await person.sees('Welcome');
  for (const [type, words] of [['text', ACCOUNT.username], ['password', ACCOUNT.password]]) {
    await person.clickOn(`input[type=${type}]`);
    await person.type(words);
  }
  await person.press('Enter');
  return person;
}

/** What `preload.ts` of 1.18 put into the page, as far as this one looks at it. */
function oldBridge() {
  const page = globalThis;
  const calls = page.asked = [];
  page.veyvox = {
    getUpdateStatus: async () => ({ capability: 'auto', status: { phase: 'checking' } }),
    onUpdateStatusChanged: (callback) => { page.tell = callback; },
    checkForUpdates: () => calls.push('check'),
    installUpdate: () => calls.push('install'),
    onScreenShareSources: (callback) => { page.askWhatToShare = callback; },
    selectScreenSource: (id) => calls.push(`share ${id}`),
  };
}

test('the old app for computers installs the new one by itself', async () => {
  const alice = await signIn('desktop', { before: oldBridge });
  await until('the page to follow the app', () => alice.evaluate("typeof window.tell === 'function'"));
  await alice.evaluate("window.tell({ capability: 'auto', status: { phase: 'ready', version: '9.8.7' } })");

  await alice.sees('Update ready');
  await alice.click('Restart now');

  await until('the app to be asked', () => alice.evaluate("window.asked.includes('install')"));
});

test('the old app for computers has a bar to move its window with, and shares nothing nobody chose', async () => {
  const [alice] = people;
  assert.equal(await alice.evaluate("getComputedStyle(document.body).paddingTop"), '32px');
  assert.equal(await alice.evaluate("document.documentElement.scrollHeight <= innerHeight"), true);

  await alice.evaluate("window.askWhatToShare([{ id: 'screen:0', name: 'Screen' }])");
  assert.deepEqual(await alice.evaluate("window.asked.filter((call) => call.startsWith('share'))"), ['share null']);
});

test('the old app for Android says where the new one is', async () => {
  const alice = await signIn('phone', { userAgent: 'Mozilla/5.0 (Linux; Android 14) AppleWebKit/537.36 Chrome/130.0 Mobile VeyvoxAndroid/1.18.7' });
  await alice.sees('is available');
  await alice.sees('Download');
});

test('a browser is told of no app', async () => {
  const alice = await signIn('browser');
  await alice.sees('Active Now');
  assert.equal(await alice.times('is available'), 0);
  assert.equal(await alice.evaluate("getComputedStyle(document.body).paddingTop"), '0px');
});
