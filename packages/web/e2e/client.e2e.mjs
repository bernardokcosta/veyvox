// Two people with a browser each on one real server.
import fs from 'node:fs';
import path from 'node:path';
import { afterAll, beforeAll, expect, it } from 'vitest';
import { until } from './cdp.mjs';
import { createApiClient } from '../src/api/client';
import { openPerson } from './browser.mjs';
import { png } from './samples.mjs';
import { openStand } from './stand.mjs';

const PASSWORD = 'a password for a test';
/** The longest wait before the client tries again, and some time to connect. */
const RECONNECTED = 40_000;

let stand;
let alice;
let bob;
/** Alice's account without her browser, for what happens while nobody is connected. */
let aliceApi;
let invitation;

async function register(name) {
  const person = await openPerson(name, stand.directory, `${stand.line.origin}/register`);
  await person.sees('Create an account');
  const fields = await person.evaluate("[...document.querySelectorAll('input')].map((input, index) => (input.id = `field-${index}`))");
  for (const [index, words] of [name, PASSWORD, PASSWORD].entries()) {
    await person.clickOn(`#${fields[index]}`);
    await person.type(words);
  }
  await person.click('Continue');
  await person.click('Get Started');
  await person.sees('Active Now');
  return person;
}

/** What went over the WebSocket from now on. */
async function follow(person) {
  const before = (await person.wire()).length;
  return async () => (await person.wire()).slice(before);
}

beforeAll(async () => {
  stand = await openStand();
  alice = await register('alice');
  bob = await register('bob');
  const token = await alice.evaluate("localStorage.getItem('veyvox_token')");
  aliceApi = createApiClient(stand.origin, () => token);
});
afterAll(async () => {
  await Promise.all([alice?.close(), bob?.close()]);
  await stand?.close();
});

it('makes a space and invites somebody', async () => {
  await alice.click('Add a Space');
  await alice.click('My Awesome Space');
  await alice.type('Club');
  await alice.click('Create');
  await alice.sees('This is the start of the conversation.');

  await alice.click('Invite People');
  invitation = await until('the invitation', () => alice.evaluate("[...document.querySelectorAll('input')].map(({ value }) => value).find((value) => value.includes('/join/'))"));
  await alice.click('Close');
  await bob.page.send('Page.navigate', { url: invitation });
  await bob.click('Join as bob');

  await bob.sees('This is the start of the conversation.');
  await alice.sees('bob');
});

it('writes, answers, edits, reacts and pins', async () => {
  await alice.say('Hello bob');
  await bob.sees('Hello bob');
  await bob.hover('Hello bob');
  await bob.click('Reply');
  await bob.type('An answer');
  await bob.press('Enter');
  await alice.sees('An answer');

  await alice.hover('An answer');
  await alice.click('👍');
  await until('the reaction', () => bob.evaluate("document.body.innerText.includes('alice reacted')"));

  await alice.hover('An answer');
  await alice.click('Pin Message');
  await bob.sees('alice pinned a message');

  await alice.press('Escape');
  await alice.clickOn('textarea');
  await alice.say('A mistake');
  await alice.hover('A mistake');
  await alice.click('Edit');
  await alice.selectAll();
  await alice.type('Corrected');
  await alice.press('Enter');
  await bob.sees('Corrected');
  await bob.misses('A mistake');
});

it('shows an uploaded picture to others', async () => {
  const file = path.join(stand.directory, 'picture.png');
  fs.writeFileSync(file, png());
  await alice.attach(file);
  await alice.say('A picture');

  await until('the picture', () => bob.evaluate("[...document.images].some(({ src, naturalWidth }) => src.includes('/api/uploads/') && naturalWidth > 0)"));
});

it('goes on where it was after a short break, without loading anything again', async () => {
  const channelId = (await bob.address()).split('/').pop();
  const wire = await follow(bob);
  const requested = bob.requests.length;

  stand.line.cut();
  for (const words of ['Missed one', 'Missed two']) {
    await aliceApi.channels.sendMessage(channelId, { content: words });
  }
  stand.line.mend();
  await bob.sees('Missed two', RECONNECTED);

  expect(await bob.times('Missed one')).toBe(1);
  expect(await bob.times('Missed two')).toBe(1);
  expect(await wire()).toContain('in resumed');
  expect(await wire()).not.toContain('in ready');
  expect(bob.requests.slice(requested).filter((request) => request.startsWith('GET /api/'))).toEqual([]);
});

it('starts a new session after the server restarted', async () => {
  const channelId = (await bob.address()).split('/').pop();
  const wire = await follow(bob);

  await stand.restart();
  await aliceApi.channels.sendMessage(channelId, { content: 'After the restart' });
  await until('a new session', async () => (await wire()).includes('in ready'), RECONNECTED);

  await bob.sees('After the restart');
  await bob.sees('Missed one');
  expect(await bob.times('After the restart')).toBe(1);
});

it('goes home when somebody is removed from the open space, and lets them come back', async () => {
  const spaceId = (await bob.address()).split('/')[2];
  const { id } = (await aliceApi.spaces.members(spaceId)).find(({ user }) => user.username === 'bob').user;

  await aliceApi.spaces.removeMember(spaceId, id);

  await until('bob to go home', async () => (await bob.address()) === '/channels/@me');
  await bob.page.send('Page.navigate', { url: invitation });
  await bob.click('Join as bob');
  await bob.sees('After the restart');
});

it('leaves a space that is deleted', async () => {
  const spaceId = (await bob.address()).split('/')[2];
  await until('both sessions', async () => (await alice.wire()).filter((event) => event === 'in ready').length > 1, RECONNECTED);

  await aliceApi.spaces.delete(spaceId);

  await until('bob to go home', async () => (await bob.address()) === '/channels/@me');
  await until('alice to go home', async () => (await alice.address()) === '/channels/@me');
});

it('asked for nothing that is not there', () => {
  // Games have a server part of their own.
  const unexpected = [...alice.refused, ...bob.refused].filter((answer) => !answer.includes('/games'));
  expect(unexpected).toEqual([]);
  expect([...alice.page.errors, ...bob.page.errors]).toEqual([]);
});
