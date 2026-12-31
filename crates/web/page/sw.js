/*
 * Keeps the page, so that it opens without a network. See the section about the page in
 * docs/systems/clients.md.
 *
 * Whoever opens the page gets the newest one, if the server says in time what that is. A new
 * version of this worker waits until the app says that nobody is in a call: whoever takes over
 * the page has to load it again.
 */

/** These are written by `veyvox-page`. */
const VERSION = '{{version}}';
const FILES = ['{{files}}'];
/** Where the languages are. The one in use is kept, and English, which has what it lacks. */
const TEXTS = '{{texts}}';

const PAGE = '/index.html';
const OWN = 'veyvox-page-';
const CACHE = OWN + VERSION;
/** What the workers of the page before this one kept. */
const BEFORE = /^workbox-precache|^veyvox-sw-protocol/;
/** How long somebody who opens the page waits for the newest one, in milliseconds. */
const PATIENCE = 2000;
/** What is never the page. */
const SERVER = /^\/(api|ws|uploads)(\/|$)/;

/** A server that lacks a file may answer with the page. Kept as a program, it never starts. */
function isWhatItSays(path, answer) {
  const isPage = (answer.headers.get('content-type') ?? '').includes('text/html');
  return answer.ok && !answer.redirected && isPage === path.endsWith('.html');
}

async function keep() {
  const cache = await caches.open(CACHE);
  await Promise.all(FILES.map(async (path) => {
    // The names of the others say what is in them.
    const isHashed = path.startsWith('/assets/');
    const answer = await fetch(path, { cache: isHashed ? 'default' : 'no-cache' });
    if (!isWhatItSays(path, answer)) {
      throw new Error(`${path} is not what it should be`);
    }
    await cache.put(path, answer);
  }));
}

async function begin() {
  for (const name of await caches.keys()) {
    if ((name.startsWith(OWN) && name !== CACHE) || BEFORE.test(name)) {
      await caches.delete(name);
    }
  }
  await clients.claim();
}

/** The newest page, or the one that is kept if there is no network or a bad one. */
async function answerPage(request) {
  const kept = await (await caches.open(CACHE)).match(PAGE);
  if (!kept) {
    return fetch(request);
  }
  const newest = fetch(PAGE, { cache: 'no-cache' })
    .then((answer) => (isWhatItSays(PAGE, answer) ? answer : kept))
    .catch(() => kept);
  const enough = new Promise((resolve) => { setTimeout(resolve, PATIENCE, kept); });
  return Promise.race([newest, enough]);
}

/**
 * The page from before the app was written in Rust lets this one take over when it runs. It may
 * not run any more with this server, so nobody waits for it.
 */
async function replaceBefore() {
  const names = await caches.keys();
  const isOwn = names.some((name) => name.startsWith(OWN) && name !== CACHE);
  if (!isOwn && names.some((name) => BEFORE.test(name))) {
    await self.skipWaiting();
  }
}

async function install() {
  await Promise.all([keep(), keepTexts()]);
  await replaceBefore();
}

async function answer(request, path) {
  const kept = await (await caches.open(CACHE)).match(path);
  return kept ?? fetch(request);
}

/** The first page gets its language before there is a worker, so the next one asks for it. */
async function keepTexts() {
  const names = (await caches.keys()).filter((name) => name.startsWith(OWN) && name !== CACHE);
  const texts = new Set(['en.json']);
  for (const name of names) {
    for (const { url } of await (await caches.open(name)).keys()) {
      if (url.includes('/texts/')) {
        texts.add(url.split('/').pop());
      }
    }
  }
  const cache = await caches.open(CACHE);
  await Promise.all([...texts].map((name) => keepText(cache, TEXTS + name)));
}

async function keepText(cache, path) {
  const answer = await fetch(path);
  if (isWhatItSays(path, answer)) {
    await cache.put(path, answer.clone());
  }
  return answer;
}

async function answerText(path) {
  const cache = await caches.open(CACHE);
  return await cache.match(path) ?? keepText(cache, path);
}

self.addEventListener('install', (event) => event.waitUntil(install()));
self.addEventListener('activate', (event) => event.waitUntil(begin()));
self.addEventListener('message', (event) => {
  if (event.data?.type === 'SKIP_WAITING') {
    self.skipWaiting();
  }
});
self.addEventListener('fetch', (event) => {
  const { request } = event;
  const { origin, pathname } = new URL(request.url);
  if (request.method !== 'GET' || origin !== self.location.origin || SERVER.test(pathname)) {
    return;
  }
  if (request.mode === 'navigate') {
    event.respondWith(answerPage(request));
  } else if (FILES.includes(pathname)) {
    event.respondWith(answer(request, pathname));
  } else if (pathname.startsWith(TEXTS)) {
    event.respondWith(answerText(pathname));
  }
});
