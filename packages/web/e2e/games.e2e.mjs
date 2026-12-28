// What the page of a game can do in a real browser.
import http from 'node:http';
import { afterAll, beforeAll, expect, it } from 'vitest';
import { openPerson } from './browser.mjs';
import { game } from './samples.mjs';
import { openStand } from './stand.mjs';

/** Says what connections it finds, in its own page and in a frame that it makes. */
const PAGES = {
  'web/index.html': '<!doctype html><script src="app.js"></script>',
  'web/app.js': `
    const found = { page: typeof RTCPeerConnection, inline: 'did not run' };
    addEventListener('message', ({ data }) => parent.postMessage({ ...found, ...data }, '*'));
    addEventListener('load', () => {
      const frame = document.createElement('iframe');
      const script = new URL('frame.js', document.baseURI).href;
      frame.srcdoc = '<script>parent.postMessage({ inline: typeof RTCPeerConnection }, "*")<\\/script><script src="' + script + '"><\\/script>';
      document.body.append(frame);
    });`,
  'web/frame.js': 'parent.postMessage({ frame: typeof RTCPeerConnection }, "*");',
};

let stand;
let publisher;
let alice;

beforeAll(async () => {
  let files = {};
  publisher = http.createServer((request, response) => {
    response.end(files[request.url.slice(1)]);
  });
  await new Promise((resolve) => { publisher.listen(0, '127.0.0.1', resolve); });
  const address = `http://127.0.0.1:${publisher.address().port}`;
  const { manifest, bundle } = game('probe', address, PAGES);
  files = { 'manifest.json': manifest, 'bundle.tar.gz': bundle };

  stand = await openStand();
  const ask = async (path, body, token) => {
    const response = await fetch(`${stand.origin}/api${path}`, {
      method: 'POST', body: JSON.stringify(body),
      headers: { 'content-type': 'application/json', ...(token && { authorization: `Bearer ${token}` }) },
    });
    const answer = await response.json();
    expect(response.ok, JSON.stringify(answer)).toBe(true);
    return answer;
  };
  const { token } = await ask('/auth/register', { username: 'alice', password: 'a password for a test' });
  await ask('/admin/games', { manifestUrl: `${address}/manifest.json` }, token);
  alice = await openPerson('alice', stand.directory, `${stand.line.origin}/login`);
  await alice.sees('Welcome');
});
afterAll(async () => {
  await alice?.close();
  await stand?.close();
  publisher?.close();
});

it('cannot connect to other computers by itself', async () => {
  const found = await alice.evaluate(`new Promise((resolve) => {
    addEventListener('message', ({ data }) => resolve(data));
    const frame = document.createElement('iframe');
    frame.sandbox = 'allow-scripts allow-pointer-lock';
    frame.src = '/api/games/probe/v/1.0.0/assets/index.html';
    document.body.append(frame);
  })`);

  expect(await alice.evaluate('typeof RTCPeerConnection')).toBe('function');
  expect(found).toEqual({ page: 'undefined', frame: 'undefined', inline: 'did not run' });
});
