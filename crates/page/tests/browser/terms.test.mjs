// Nobody gets past the terms of Veyvox and of the server.
import assert from 'node:assert/strict';
import { after, before, test } from 'node:test';
import { until } from './cdp.mjs';
import { openPerson } from './person.mjs';
import { ask, openStand } from './stand.mjs';

const PASSWORD = 'a password for a test';

let stand;
let admin;
let alice;

const decide = (termsOfUse) => ask(stand.origin, '/settings/instance', { method: 'PATCH', body: { termsOfUse }, token: admin });
const canGoOn = () => alice.evaluate("![...document.querySelectorAll('button')].find((button) => button.innerText === 'Continue').disabled");
const acceptServer = () => alice.click(`I have read and accept the terms of the server ${new URL(stand.line.origin).host}.`);

before(async () => {
  stand = await openStand();
  const body = { username: 'alice', password: PASSWORD, acceptedTerms: { veyvox: 1 } };
  ({ token: admin } = await ask(stand.origin, '/auth/register', { method: 'POST', body }));
  await decide('Be kind.');
  alice = await openPerson('alice', stand.directory, `${stand.line.origin}/login`);
});
after(async () => {
  await alice?.close();
  await stand?.close();
});

test('asks for every box before anybody can sign in', async () => {
  await alice.sees('Before you go on');
  assert.equal(await alice.times('Welcome back!'), 0);

  await alice.click('I am at least 18 years old and of full legal age where I live.');
  assert.equal(await canGoOn(), false);
  await alice.click('I have read and accept the Terms of Use and the Privacy Policy of Veyvox.');
  assert.equal(await canGoOn(), false);
  await acceptServer();
  await until('the way on', canGoOn);
});

test('shows the terms of the server', async () => {
  await alice.click(`${new URL(stand.line.origin).host}: Terms of Use`);

  await alice.sees('Be kind.');
});

test('lets whoever agreed sign in, and the account knows it', async () => {
  await alice.click('Continue');
  await alice.sees('Welcome back!');
  for (const [type, words] of [['text', 'alice'], ['password', PASSWORD]]) {
    await alice.clickOn(`input[type=${type}]`);
    await alice.type(words);
  }
  await alice.press('Enter');

  await alice.sees('Active Now');
});

test('asks nobody twice, and everybody again when the terms change', async () => {
  await alice.page.send('Page.reload');
  await alice.sees('Active Now');

  await decide('Be very kind.');
  await alice.page.send('Page.reload');
  await alice.sees('Before you go on');

  await alice.click('I am at least 18 years old and of full legal age where I live.');
  await acceptServer();
  await alice.click('I have read and accept the Terms of Use and the Privacy Policy of Veyvox.');
  await alice.click('Continue');
  await alice.sees('Active Now');
});

test('the page of the terms says what the server runs and where its source is', async () => {
  await alice.click('Settings');
  await alice.click('Terms and privacy');

  await alice.sees('View the source code of the version this instance is running (AGPL-3.0)');
  await alice.sees('Source code (AGPL)');
});
