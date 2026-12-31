// The page of the friends: finding one, answering a request, writing, calling and removing.
import assert from 'node:assert/strict';
import { after, before, test } from 'node:test';
import { until } from './cdp.mjs';
import { openPerson } from './person.mjs';
import { ask, openStand } from './stand.mjs';

const PASSWORD = 'a password for a test';
const FIND = 'Find or start a conversation';
/** One of Online, All and Pending. The number in it changes, so it is not found by its words. */
const tab = (place) => `.page-tab:nth-child(${place})`;

let stand;
let token;
let alice;

const register = async (username) => {
  const body = { username, password: PASSWORD, acceptedTerms: { veyvox: 1 } };
  return (await ask(stand.origin, '/auth/register', { method: 'POST', body })).token;
};
const askAlice = (from) => ask(stand.origin, '/social/requests', { method: 'POST', token: from, body: { username: 'alice' } });
const friends = async () => (await ask(stand.origin, '/social/friends', { token })).length;

before(async () => {
  stand = await openStand();
  token = await register('alice');
  for (const name of ['bob', 'carol']) {
    const own = await register(name);
    await ask(stand.origin, '/users/@me', { method: 'PATCH', token: own, body: { discoverable: false } });
    await askAlice(own);
    const [{ id }] = await ask(stand.origin, '/social/requests', { token });
    await ask(stand.origin, `/social/requests/${id}`, { method: 'PATCH', token, body: { status: 'accepted' } });
  }
  await askAlice(await register('dave'));

  alice = await openPerson('alice', stand.directory, `${stand.line.origin}/login`);
  await alice.agree();
  await alice.sees('Welcome back!');
  for (const [type, words] of [['text', 'alice'], ['password', PASSWORD]]) {
    await alice.clickOn(`input[type=${type}]`);
    await alice.type(words);
  }
  await alice.press('Enter');
  await alice.sees('Add Friend');
});
after(async () => {
  await alice?.close();
  await stand?.close();
});

test('leads to all friends when nobody is online', async () => {
  await alice.sees("No one's online right now.");
  await alice.click('All Friends — 2');
  await alice.sees('@bob');
  await alice.sees('@carol');
});

test('finds a friend who hides from everybody else in the search at the side', async () => {
  await alice.click(FIND);
  await alice.type('CAR');
  await alice.sees('USERS');
  await until('one person', () => alice.evaluate("document.querySelectorAll('[role=option]').length === 1"));
  await alice.press('Escape');
  assert.equal(await alice.evaluate("document.querySelectorAll('.friends-page input').length"), 0);
});

test('answers somebody who asks', async () => {
  await alice.clickOn(tab(3));
  await alice.sees('@dave');
  await alice.click('Accept');
  await alice.sees('No pending requests');
  assert.equal(await friends(), 3);
});

test('shows the own name for others to add', async () => {
  await alice.click('Add Friend');
  await alice.sees('Give it to whoever wants to add you.');
});

test('removes a friend only after a question', async () => {
  await alice.clickOn(tab(2));
  await alice.sees('@carol');
  await alice.click('More actions');
  await alice.click('Remove Friend');
  await alice.sees('Are you sure you want to remove dave as a friend?');
  assert.equal(await friends(), 3);

  await alice.press('Escape');
  await alice.misses('Are you sure');
  assert.equal(await friends(), 3);

  await alice.click('More actions');
  await alice.click('Remove Friend');
  await alice.sees('Are you sure');
  await alice.click('Remove');
  await alice.misses('@dave');
  assert.equal(await friends(), 2);
});

test('calls a friend from the list', async () => {
  await alice.click('Start Voice Call');
  await until('the call', async () => (await alice.wire()).includes('out dm_call_start'));
  await alice.click('Cancel');
});
