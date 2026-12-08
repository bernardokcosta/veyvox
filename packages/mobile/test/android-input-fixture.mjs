import assert from 'node:assert/strict';
import { readFileSync, writeFileSync } from 'node:fs';

const [mode, origin, fixture] = process.argv.slice(2);
const username = 'android_preview';
const password = 'apk-test-only-password';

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

if (mode === 'seed') {
  const { token } = await api('/auth/register', { body: { username, password, displayName: 'Android preview' } });
  const space = await api('/spaces', { token, body: { name: 'Android parity fixture' } });
  const channel = await api(`/spaces/${space.id}/channels`, {
    token,
    body: { name: 'android-smoke', type: 'text' },
  });
  await api(`/channels/${channel.id}/messages`, { token, body: { content: 'Fixture came from Veyvox' } });
  await api(`/channels/${channel.id}/messages`, {
    token,
    body: { content: `[Device permissions check](${origin}/api/android-media-probe.html)` },
  });
  writeFileSync(fixture, JSON.stringify({ token, channelId: channel.id }), { mode: 0o600 });
} else if (mode === 'verify') {
  const { token, channelId } = JSON.parse(readFileSync(fixture, 'utf8'));
  const result = await api(`/channels/${channelId}/messages`, { token });
  const messages = Array.isArray(result) ? result : result.messages;
  assert.ok(messages.some(message => message.content === 'Message sent from Android'), 'The Android message was not stored');
  console.log('Verified Android chat message through the Veyvox API');
} else {
  throw new Error('Expected seed or verify');
}
