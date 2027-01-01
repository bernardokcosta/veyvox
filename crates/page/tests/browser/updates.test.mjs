// The page about updates of the server. What the server would say about GitHub and the updater is
// played in the browser, so that nothing is asked and nothing is installed.
import assert from 'node:assert/strict';
import { after, before, test } from 'node:test';
import { until } from './cdp.mjs';
import { openPerson } from './person.mjs';
import { ask, openStand } from './stand.mjs';

const PASSWORD = 'a password for a test';
const READY = { state: 'ready', version: null, reason: null, at: 1 };

let stand;
let admin;

/* global window, location, Response -- this one runs in the browser */
/** Answers for the server. Its page is loaded after this. */
function playUpdates() {
  const real = window.fetch;
  const STATUS = {
    current: { version: '2.0.0', commit: null },
    latest: { version: '2.1.0', url: 'https://github.com/bernardokcosta/veyvox/releases/tag/v2.1.0', publishedAt: '2026-12-01T00:00:00Z' },
    state: 'update-available',
    checkedAt: Date.now(),
    checkEnabled: true,
    reason: null,
    channel: 'prebuilt',
    automatic: true,
    updater: { state: 'missing', version: null, reason: null, at: null },
  };
  window.played = { status: STATUS, isAway: false, asked: [] };
  window.fetch = async (request, options) => {
    const { pathname } = new URL(request.url ?? request, location.href);
    if (!pathname.startsWith('/api/admin/instance/update')) return real(request, options);
    const { played } = window;
    played.asked.push(`${request.method ?? options?.method ?? 'GET'} ${pathname}`);
    if (played.isAway) throw new TypeError('Failed to fetch');
    if (pathname.endsWith('/update')) {
      played.status.updater = { state: 'requested', version: '2.1.0', reason: null, at: Date.now() };
    }
    const answer = new Response(JSON.stringify(played.status), { headers: { 'content-type': 'application/json' } });
    // One that is made here has no address, and the client reads it.
    return Object.defineProperty(answer, 'url', { value: new URL(pathname, location.href).href });
  };
}

/** What the server says from now on, and the page asks again. */
async function serverSays(change, { looksAgain = true } = {}) {
  await admin.evaluate(`Object.assign(window.played.status, ${JSON.stringify(change)}) && true`);
  if (looksAgain) await admin.click('Check again');
}

before(async () => {
  stand = await openStand();
  await ask(stand.origin, '/auth/register', { method: 'POST', body: { username: 'alice', password: PASSWORD, acceptedTerms: { veyvox: 1 } } });
  admin = await openPerson('alice', stand.directory, `${stand.line.origin}/login`, { before: playUpdates });
  await admin.agree();
  await admin.sees('Welcome back!');
  for (const [type, words] of [['text', 'alice'], ['password', PASSWORD]]) {
    await admin.clickOn(`input[type=${type}]`);
    await admin.type(words);
  }
  await admin.press('Enter');
  await admin.sees('Add Friend');
  await admin.click('View');
  await admin.click('Updates');
});
after(async () => {
  await admin?.close();
  await stand?.close();
});

test('shows the command where the server cannot update itself yet', async () => {
  await admin.sees('Veyvox 2.1.0 is available');
  await admin.sees('./update.sh');
  await admin.sees('This server cannot update itself yet.');
  await admin.misses('Update now');
});

test('decides whether the server updates itself', async () => {
  const token = await admin.evaluate("localStorage.getItem('veyvox_token')");
  const isOn = async () => (await ask(stand.origin, '/settings/instance', { token })).autoUpdate;
  assert.equal(await isOn(), true, 'it does unless somebody decides otherwise');

  await admin.click('Update automatically');
  await until('it to be off', async () => !(await isOn()));
  await admin.click('Update automatically');
  await until('it to be on', isOn);
});

test('says why an update did not work', async () => {
  await serverSays({ updater: { ...READY, state: 'failed', version: '2.1.0', reason: 'unhealthy' } });
  await admin.sees('The last update did not work');
  await admin.sees('Update now');
});

test('updates the server, which is away for a moment', async () => {
  await serverSays({ updater: READY });
  await admin.misses('The last update did not work');

  await admin.click('Update now');
  await admin.sees('Installing Veyvox 2.1.0…');
  assert.ok(await admin.evaluate("window.played.asked.includes('POST /api/admin/instance/update')"));

  await admin.evaluate('(window.played.isAway = true, window.played.asked = [])');
  await until('it to ask while there is no answer', () => admin.evaluate('window.played.asked.length > 1'), 15_000);
  await admin.sees('Installing Veyvox 2.1.0…');

  await serverSays({ current: { version: '2.1.0', commit: null }, state: 'up-to-date', updater: { ...READY, state: 'done', version: '2.1.0' } }, { looksAgain: false });
  await admin.evaluate('(window.played.isAway = false, true)');
  await admin.sees('You are on the latest release.');
  await admin.misses('Installing');
});
