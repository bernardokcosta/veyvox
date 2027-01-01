// Two people with a browser each on one real server.
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { after, before, test } from 'node:test';
import { until } from './cdp.mjs';
import { openPerson } from './person.mjs';
import { heavier, png } from './samples.mjs';
import { ask, openStand } from './stand.mjs';

const PASSWORD = 'a password for a test';
/** The longest wait before the client tries again, and some time to connect. */
const RECONNECTED = 40_000;
/** What opens the menu of a space. */
const SPACE_NAME = '.h-12 > button[aria-haspopup="menu"]';

let stand;
let alice;
let bob;
/** Asks for something as alice without her browser, for what happens while nobody is connected. */
let asAlice;
let invitation;

async function register(name, { picture } = {}) {
  const person = await openPerson(name, stand.directory, `${stand.line.origin}/register`);
  await person.agree();
  await person.sees('Create an account');
  const fields = await person.evaluate("[...document.querySelectorAll('input')].map((input, index) => (input.id = `field-${index}`))");
  for (const [index, words] of [name, PASSWORD, PASSWORD].entries()) {
    await person.clickOn(`#${fields[index]}`);
    await person.type(words);
  }
  await person.click('Continue');
  if (picture) {
    await person.attach(picture, 'Upload photo');
    await person.click('Apply');
    await person.misses('Crop Avatar');
  }
  await person.click('Get Started');
  await person.sees('Add Friend');
  return person;
}

/** What went over the WebSocket from now on. */
async function follow(person) {
  const before = (await person.wire()).length;
  return async () => (await person.wire()).slice(before);
}

before(async () => {
  stand = await openStand();
  alice = await register('alice');
  const picture = path.join(stand.directory, 'bob.png');
  fs.writeFileSync(picture, png(200));
  bob = await register('bob', { picture });
  const token = await alice.evaluate("localStorage.getItem('veyvox_token')");
  asAlice = (path, method, body) => ask(stand.origin, path, { method, body, token });
});
after(async () => {
  await Promise.all([alice?.close(), bob?.close()]);
  await stand?.close();
});

test('makes a space and invites somebody', async () => {
  await alice.click('Add a Space');
  await alice.click('My Awesome Space');
  await alice.type('Club');
  await alice.click('Create');
  await alice.sees('This is the start of the conversation.');

  await alice.clickOn(SPACE_NAME);
  await alice.click('Invite People');
  invitation = await until('the invitation', () => alice.evaluate("[...document.querySelectorAll('input')].map(({ value }) => value).find((value) => value.includes('/join/'))"));
  await alice.click('Close');
  await bob.page.send('Page.navigate', { url: invitation });
  await bob.click('Join as bob');

  await bob.sees('This is the start of the conversation.');
  await alice.sees('bob');
});

test('makes a category and a channel from the name of the space, and changes the channel', async () => {
  await alice.clickOn(SPACE_NAME);
  await alice.click('Create Channel or Category');
  await alice.clickOn('.page-tab:last-child');
  await alice.type('Plans');
  await alice.click('Create Category');
  await alice.sees('PLANS');
  assert.equal(await bob.times('PLANS'), 0);

  await alice.clickOn(SPACE_NAME);
  await alice.click('Create Channel or Category');
  await alice.type('Summer Trip');
  await alice.click('No Category');
  await alice.click('Plans');
  // The plus of a category has the same name.
  await alice.clickOn('.btn-primary');
  await bob.sees('summer-trip');
  await bob.sees('PLANS');

  await alice.hover('summer-trip');
  await alice.click('Channel Settings');
  await alice.click('Channel Name');
  await alice.selectAll();
  await alice.type('Winter Trip');
  await alice.click("What's this channel about?");
  await alice.type('Snow');
  await alice.click('Save');
  await bob.sees('winter-trip');
  await bob.click('winter-trip');
  await bob.sees('Snow');
  await alice.press('Escape');

  // The tests after this one are about the first channel.
  await bob.click('general');
  await alice.click('general');
});

test('offers in the name of a space only what somebody may do', async () => {
  await bob.clickOn(SPACE_NAME);
  await bob.sees('Leave Space');
  await bob.misses('Create Channel or Category');

  await bob.clickOn(SPACE_NAME);
  await bob.misses('Leave Space');
});

test('shows the picture that somebody chose while they signed up', async () => {
  const shown = "[...document.images].some(({ src, naturalWidth }) => src.includes('/api/uploads/') && naturalWidth > 0)";
  await until('the picture of bob', () => alice.evaluate(shown));
});

test('writes, answers, edits, reacts and pins', async () => {
  await alice.say('Hello bob');
  await bob.sees('Hello bob');
  await bob.hover('Hello bob');
  await bob.click('Reply');
  await bob.type('An answer');
  await bob.press('Enter');
  await alice.sees('An answer');

  await alice.hover('An answer');
  await alice.click('👍');
  await until('the reaction', () => bob.evaluate("!!document.querySelector('[aria-description=\"alice reacted\"]')"));

  await alice.hover('An answer');
  await alice.click('More actions');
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

test('asks before it deletes a message', async () => {
  await alice.say('Not for long');
  await bob.sees('Not for long');

  await alice.hover('Not for long');
  await alice.click('More actions');
  await alice.click('Delete Message');
  await alice.sees('Confirm delete');
  assert.equal(await bob.times('Not for long'), 1);

  await alice.click('Confirm delete');
  await bob.misses('Not for long');
});

test('shows an uploaded picture to others', async () => {
  const file = path.join(stand.directory, 'picture.png');
  fs.writeFileSync(file, png());
  await alice.attach(file);
  await alice.say('A picture');

  await until('the picture', () => bob.evaluate("[...document.images].some(({ src, naturalWidth }) => src.includes('/api/uploads/') && naturalWidth > 0)"));
});

const FILMS = path.join(import.meta.dirname, '../../..');
const HEAVY = 9 * 1024 * 1024;

// The one turned stands on its side in the file, as phones write them.
for (const [film, width, height] of [['rtc/tests/films/h264.mp4', 96, 54], ['film/tests/films/turned.mov', 180, 320]]) {
  test(`makes a heavy film lighter before it is sent: ${path.basename(film)}`, async (context) => {
    const encodes = await alice.evaluate("(async () => 'VideoEncoder' in window && (await VideoEncoder.isConfigSupported({ codec: 'avc1.42e028', width: 640, height: 360 })).supported)()");
    if (!encodes) {
      context.skip('this browser has no encoder for it');
      return;
    }
    const file = path.join(stand.directory, path.basename(film));
    fs.writeFileSync(file, heavier(fs.readFileSync(path.join(FILMS, film)), HEAVY));
    await alice.attach(file);
    await alice.say(`A film of ${width}`);

    const sent = await until('the film', () => bob.evaluate(`(() => {
      const film = [...document.querySelectorAll('video')].find(({ videoWidth, videoHeight }) => videoWidth === ${width} && videoHeight === ${height});
      return film && { address: film.src, length: film.duration };
    })()`), 30_000);
    const size = await bob.evaluate(`fetch(${JSON.stringify(sent.address)}).then((answer) => answer.blob()).then(({ size }) => size)`);
    assert.ok(size < 1024 * 1024, `${size} bytes`);
    assert.ok(sent.length > 0.5, `${sent.length} seconds`);
  });
}

test('goes on where it was after a short break, without loading anything again', async () => {
  const channelId = (await bob.address()).split('/').pop();
  const wire = await follow(bob);
  const requested = bob.requests.length;

  stand.line.cut();
  for (const words of ['Missed one', 'Missed two']) {
    await asAlice(`/channels/${channelId}/messages`, 'POST', { content: words });
  }
  stand.line.mend();
  await bob.sees('Missed two', RECONNECTED);

  assert.equal(await bob.times('Missed one'), 1);
  assert.equal(await bob.times('Missed two'), 1);
  assert.ok((await wire()).includes('in resumed'));
  assert.ok(!(await wire()).includes('in ready'));
  assert.deepEqual(bob.requests.slice(requested).filter((request) => request.startsWith('GET /api/')), []);
});

test('starts a new session after the server restarted', async () => {
  const channelId = (await bob.address()).split('/').pop();
  const wire = await follow(bob);

  await stand.restart();
  await asAlice(`/channels/${channelId}/messages`, 'POST', { content: 'After the restart' });
  await until('a new session', async () => (await wire()).includes('in ready'), RECONNECTED);

  await bob.sees('After the restart');
  await bob.sees('Missed one');
  assert.equal(await bob.times('After the restart'), 1);
});

test('goes home when somebody is removed from the open space, and lets them come back', async () => {
  const spaceId = (await bob.address()).split('/')[2];
  const { id } = (await asAlice(`/spaces/${spaceId}/members`)).find(({ user }) => user.username === 'bob').user;

  await asAlice(`/spaces/${spaceId}/members/${id}`, 'DELETE');

  await until('bob to go home', async () => (await bob.address()) === '/channels/@me');
  await bob.page.send('Page.navigate', { url: invitation });
  await bob.click('Join as bob');
  await bob.sees('After the restart');
});

test('changes a space in one form, and saves it at once', async () => {
  const spaceId = (await alice.address()).split('/')[2];
  await alice.clickOn(SPACE_NAME);
  await alice.click('Space Settings');
  await alice.click('Space Name');
  await alice.selectAll();
  await alice.type('Night Club');
  await alice.click('Request to Join');
  await alice.click('Description');
  await alice.type('Music until late');
  await alice.click('Save');
  await alice.sees('Settings saved');

  const { name, visibility, description } = await asAlice(`/spaces/${spaceId}`);
  assert.deepEqual({ name, visibility, description }, { name: 'Night Club', visibility: 'request', description: 'Music until late' });
  await alice.click('Close settings');
});

test('leaves a space that is deleted', async () => {
  const spaceId = (await bob.address()).split('/')[2];
  await until('both sessions', async () => (await alice.wire()).filter((event) => event === 'in ready').length > 1, RECONNECTED);

  await asAlice(`/spaces/${spaceId}`, 'DELETE');

  await until('bob to go home', async () => (await bob.address()) === '/channels/@me');
  await until('alice to go home', async () => (await alice.address()) === '/channels/@me');
});

/** Makes a space as alice, and gives the link into it. */
async function spaceOfAlice(about) {
  const { id } = await asAlice('/spaces', 'POST', about);
  const { inviteCode } = await asAlice(`/spaces/${id}/invite`, 'POST', {});
  return `${stand.line.origin}/join/${inviteCode}`;
}

test('shows how a new space is going to look, and keeps it while somebody looks at the other way', async () => {
  const named = (name) => `[...document.querySelectorAll('[role=dialog] .card')].some(({ textContent }) => textContent.includes(${JSON.stringify(name)}))`;
  await alice.click('Add a Space');
  await alice.click('My Awesome Space');
  await alice.type('Chess');
  await until('the name on the card', () => alice.evaluate(named('Chess')));
  await alice.click('Public');
  await alice.sees('People with an invitation can join instantly');

  await alice.click('Join');
  await alice.misses('People with an invitation can join instantly');
  await alice.click('Create');

  assert.ok(await alice.evaluate(named('Chess')));
  await alice.sees('People with an invitation can join instantly');
  await alice.click('Close');
});

test('shows where an invite leads before somebody enters with it', async () => {
  const link = await spaceOfAlice({ name: 'Reading', description: 'Books of all kinds', visibility: 'public' });
  await bob.click('Add a Space');
  await bob.click('Join');
  await bob.type('https://other.example/join/abc');
  await bob.sees('Invalid invite link');

  await bob.selectAll();
  await bob.type(link);
  await bob.sees('Books of all kinds');
  await bob.sees('1 member');
  await bob.misses('Invalid invite link');
  await bob.click('Join Space');

  await bob.sees('This is the start of the conversation.');
});

test('asks the managers of a space that wants it', async () => {
  const link = await spaceOfAlice({ name: 'Quiet', visibility: 'request' });
  await bob.click('Add a Space');
  await bob.click('Join');
  await bob.type(link);
  await bob.sees('This space takes join requests.');
  await bob.click('Send Request');

  await bob.sees('Request sent.');
  await bob.click('Done');
  await bob.misses('Request sent.');
});

test('asked for nothing that is not there', () => {
  // Games have a server part of their own.
  const unexpected = [...alice.refused, ...bob.refused].filter((answer) => !answer.includes('/games'));
  assert.deepEqual(unexpected, []);
  assert.deepEqual([...alice.page.errors, ...bob.page.errors], []);
});
