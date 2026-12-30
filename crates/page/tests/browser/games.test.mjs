// What the page of a game can do in a real browser.
import assert from 'node:assert/strict';
import http from 'node:http';
import { after, before, test } from 'node:test';
import { openPerson } from './person.mjs';
import { game } from './samples.mjs';
import { ask, openStand } from './stand.mjs';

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

before(async () => {
  let files = {};
  publisher = http.createServer((request, response) => {
    response.end(files[request.url.slice(1)]);
  });
  await new Promise((resolve) => { publisher.listen(0, '127.0.0.1', resolve); });
  const address = `http://127.0.0.1:${publisher.address().port}`;
  const { manifest, bundle } = game('probe', address, PAGES);
  files = { 'manifest.json': manifest, 'bundle.tar.gz': bundle };

  stand = await openStand();
  const { token } = await ask(stand.origin, '/auth/register', { method: 'POST', body: { username: 'alice', password: 'a password for a test', acceptedTerms: { veyvox: 1 } } });
  await ask(stand.origin, '/admin/games', { method: 'POST', body: { manifestUrl: `${address}/manifest.json` }, token });
  alice = await openPerson('alice', stand.directory, `${stand.line.origin}/login`);
  await alice.agree();
  await alice.sees('Welcome');
});
after(async () => {
  await alice?.close();
  await stand?.close();
  publisher?.close();
});

test('cannot connect to other computers by itself', async () => {
  const found = await alice.evaluate(`new Promise((resolve) => {
    addEventListener('message', ({ data }) => resolve(data));
    const frame = document.createElement('iframe');
    frame.sandbox = 'allow-scripts allow-pointer-lock';
    frame.src = '/api/games/probe/v/1.0.0/assets/index.html';
    document.body.append(frame);
  })`);

  assert.equal(await alice.evaluate('typeof RTCPeerConnection'), 'function');
  assert.deepEqual(found, { page: 'undefined', frame: 'undefined', inline: 'did not run' });
});
