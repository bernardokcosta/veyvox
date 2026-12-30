// What somebody decides about their privacy, and what an admin learns of failures.
import assert from 'node:assert/strict';
import { after, before, test } from 'node:test';
import { until } from './cdp.mjs';
import { openPerson } from './person.mjs';
import { ask, openStand } from './stand.mjs';

const PASSWORD = 'a password for a test';
const REPORTS = 'Send error reports to this server';
const DIRECT = 'Allow direct connections in games (peer to peer)';

let stand;
let token;
let alice;

const own = async () => (await ask(stand.origin, '/users/@me', { token })).user;
const isReported = () => alice.requests.filter((request) => request === 'POST /api/diagnostics').length;
const connections = async () => (await alice.wire()).filter((note) => ['in ready', 'in resumed'].includes(note)).length;
/** The page loses the server for a moment. */
const fail = async () => {
  const before = await connections();
  stand.line.cut();
  await new Promise((resolve) => { setTimeout(resolve, 500); });
  stand.line.mend();
  await until('the server to be back', async () => (await connections()) > before, 20_000);
};

before(async () => {
  stand = await openStand();
  const body = { username: 'alice', password: PASSWORD, acceptedTerms: { veyvox: 1 } };
  ({ token } = await ask(stand.origin, '/auth/register', { method: 'POST', body }));
  alice = await openPerson('alice', stand.directory, `${stand.line.origin}/login`);
  await alice.agree();
  await alice.sees('Welcome back!');
  for (const [type, words] of [['text', 'alice'], ['password', PASSWORD]]) {
    await alice.clickOn(`input[type=${type}]`);
    await alice.type(words);
  }
  await alice.press('Enter');
  await alice.sees('Active Now');
});
after(async () => {
  await alice?.close();
  await stand?.close();
});

test('shows both choices, which are on until somebody turns them off', async () => {
  await alice.click('User Settings');
  await alice.click('Privacy');
  await alice.sees(REPORTS);
  await alice.sees(DIRECT);

  const { directConnections, errorReports } = await own();
  assert.deepEqual({ directConnections, errorReports }, { directConnections: true, errorReports: true });
});

test('a failure in the page reaches the server, where an admin sees it', async () => {
  await fail();

  await until('the report', () => isReported() > 0, 15_000);
  await until('the failure in the list', async () => {
    const { failures } = await ask(stand.origin, '/admin/diagnostics/failures', { token });
    return failures.some((failure) => failure.source === 'client' && failure.client === 'web');
  }, 15_000);
  await alice.click('Instance');
  await alice.click('Errors');
  await alice.sees('Copy all');
});

test('the account keeps what was turned off, and nothing is reported any more', async () => {
  await alice.click('Privacy');
  await alice.click(DIRECT);
  await until('direct connections to be off', async () => !(await own()).directConnections);
  await alice.click(REPORTS);
  await until('reports to be off', async () => !(await own()).errorReports);

  const before = isReported();
  await fail();
  // Reports wait for 5 seconds.
  await new Promise((resolve) => { setTimeout(resolve, 6_500); });
  assert.equal(isReported(), before);
});
