// What the app is tried with, see smoke.sh.
//
// Usage: node fixture.mjs seed <server> <file>     makes a person and a space with a message
//        node fixture.mjs sent <server> <file> <text>     fails if nobody wrote that there
//        node fixture.mjs say  <server> <file> <text>     another person writes this
import assert from 'node:assert/strict';
import { readFileSync, writeFileSync } from 'node:fs';

const [mode, origin, file, text] = process.argv.slice(2);
const password = 'only-for-this-test';

async function api(path, { token, body } = {}) {
  const headers = {};
  if (token) headers.authorization = `Bearer ${token}`;
  if (body !== undefined) headers['content-type'] = 'application/json';
  const response = await fetch(`${origin}/api${path}`, {
    method: body === undefined ? 'GET' : 'POST',
    headers,
    body: body === undefined ? undefined : JSON.stringify(body),
    signal: globalThis.AbortSignal.timeout(5_000),
  });
  assert.ok(response.ok, `${path} returned ${response.status}`);
  return response.json();
}

const register = (username, displayName) =>
  api('/auth/register', { body: { username, password, displayName, acceptedTerms: { veyvox: 1 } } });

if (mode === 'seed') {
  const alice = await register('alice', 'Alice');
  const bob = await register('bob', 'Bob');
  const space = await api('/spaces', { token: bob.token, body: { name: 'Garden Club' } });
  const channel = await api(`/spaces/${space.id}/channels`, {
    token: bob.token,
    body: { name: 'plants', type: 'text' },
  });
  const { inviteCode } = await api(`/spaces/${space.id}/invite`, { token: bob.token, body: {} });
  await api('/spaces/join', { token: alice.token, body: { inviteCode } });
  await api(`/channels/${channel.id}/messages`, {
    token: bob.token,
    body: { content: 'The roses are out' },
  });
  writeFileSync(file, JSON.stringify({ token: bob.token, channelId: channel.id }), { mode: 0o600 });
} else {
  const { token, channelId } = JSON.parse(readFileSync(file, 'utf8'));
  if (mode === 'say') {
    await api(`/channels/${channelId}/messages`, { token, body: { content: text } });
  } else {
    assert.equal(mode, 'sent');
    const result = await api(`/channels/${channelId}/messages`, { token });
    const messages = Array.isArray(result) ? result : result.messages;
    const isThere = ({ content, attachments }) =>
      content === text || attachments.some(({ originalName }) => originalName === text);
    assert.ok(messages.some(isThere), `"${text}" is not there`);
  }
}
