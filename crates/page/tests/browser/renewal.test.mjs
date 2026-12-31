// How a browser gets a new version of the page, and what it does without a network.
import assert from 'node:assert/strict';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { afterEach, beforeEach, test } from 'node:test';
import { until } from './cdp.mjs';
import { openPerson } from './person.mjs';

const ROOT = path.resolve(import.meta.dirname, '../../../..');
const BUILT = process.env.VEYVOX_WEB_DIR ?? path.join(ROOT, 'target/page');
/** Files that name others. */
const NAMES_OTHERS = /\.(html|js|css)$/;
const NEXT = 'thenextone';

const directory = fs.mkdtempSync(path.join(os.tmpdir(), 'veyvox-renewal-'));
const web = path.join(directory, 'web');
process.env.VEYVOX_WEB_DIR = web;
const { openStand } = await import('./stand.mjs');

let stand;
let alice;

beforeEach(async () => {
  deliver(BUILT);
  stand = await openStand();
});
afterEach(async () => {
  await alice?.close();
  alice = undefined;
  await stand?.close();
});
process.on('exit', () => fs.rmSync(directory, { recursive: true, force: true }));

function deliver(from) {
  fs.rmSync(web, { recursive: true, force: true });
  fs.cpSync(from, web, { recursive: true });
}

/** The same page as if something in it were another: its files have other names. */
function deliverNext() {
  const [, version] = /data-assets="\/assets\/([^"]+)"/.exec(fs.readFileSync(path.join(web, 'index.html'), 'utf8'));
  fs.renameSync(path.join(web, 'assets', version), path.join(web, 'assets', NEXT));
  for (const name of fs.readdirSync(web, { recursive: true })) {
    const file = path.join(web, name);
    if (!NAMES_OTHERS.test(name) || !fs.statSync(file).isFile()) continue;
    const words = fs.readFileSync(file, 'utf8');
    const changed = words.replaceAll(version, NEXT).replace(/^const VERSION = .*$/m, `const VERSION = '${NEXT}';`);
    if (changed === words) continue;
    fs.writeFileSync(file, changed);
    for (const packed of ['.br', '.gz']) fs.rmSync(file + packed, { force: true });
  }
}

const open = async (options) => {
  alice = await openPerson('alice', stand.directory, `${stand.line.origin}/login`, options);
};
const visit = () => alice.page.send('Page.navigate', { url: `${stand.line.origin}/login` });
const version = () => alice.evaluate("document.documentElement?.dataset.assets?.split('/').pop()");
const isKept = (name) => alice.evaluate(`Promise.all([navigator.serviceWorker.getRegistration('/'), caches.keys()])
  .then(([it, names]) => it?.active?.state === 'activated' && !it.waiting && !it.installing
    && names.some((name) => name.startsWith('veyvox-page-') && (${name === NEXT} === name.endsWith(${JSON.stringify(NEXT)}))))`);
const starts = () => alice.sees('Before you go on', 30_000);

test('whoever opens the page gets the newest one at once, and it is not loaded twice', async () => {
  await open();
  await starts();
  await until('the page to be kept', () => isKept(), 30_000);

  deliverNext();
  await visit();
  await until('a page', version);
  assert.equal(await version(), NEXT);
  await alice.evaluate('window.isTheSame = true');

  await until('the new page to be kept', () => isKept(NEXT), 30_000);
  await starts();
  assert.equal(await alice.evaluate('window.isTheSame'), true);
});

test('a page that stays open becomes the new one', async () => {
  await open();
  await starts();
  await until('the page to be kept', () => isKept(), 30_000);

  deliverNext();
  // It asks by itself every minute.
  await alice.evaluate("navigator.serviceWorker.getRegistration('/').then((it) => it.update()).then(() => true)");

  await until('the new page', async () => await version().catch(() => null) === NEXT, 30_000);
});

test('a page becomes the new one that is older than the first worker', async () => {
  await open({
    before: () => {
      const container = globalThis.navigator.serviceWorker;
      const register = container.register.bind(container);
      const mayBegin = new Promise((resolve) => { globalThis.beginToKeep = resolve; });
      container.register = async (...words) => {
        await mayBegin;
        return register(...words);
      };
      if (globalThis.sessionStorage.getItem('was here')) globalThis.beginToKeep();
      globalThis.sessionStorage.setItem('was here', 'yes');
    },
  });
  await starts();

  deliverNext();
  await alice.evaluate('window.beginToKeep()');

  await until('the new page', async () => await version().catch(() => null) === NEXT, 30_000);
});

test('the page opens without a network', async () => {
  await open();
  await starts();
  await until('the page to be kept', () => isKept(), 30_000);
  const before = await version();

  stand.line.cut();
  await visit();

  await starts();
  assert.equal(await version(), before);
});

test('a page of before that does not run any more is replaced without its help', async () => {
  const broken = path.join(directory, 'broken');
  fs.mkdirSync(broken, { recursive: true });
  fs.writeFileSync(path.join(broken, 'index.html'), `<!doctype html><title>old</title>
    <p>An old page</p><script src="/old.js"></script>`);
  fs.writeFileSync(path.join(broken, 'old.js'), "navigator.serviceWorker.register('/sw.js');");
  fs.writeFileSync(path.join(broken, 'sw.js'), `
    const kept = caches.open('workbox-precache-v2-test');
    self.addEventListener('install', (event) => event.waitUntil(kept.then((it) => it.addAll(['/index.html', '/old.js']))));
    self.addEventListener('activate', (event) => event.waitUntil(clients.claim()));
    self.addEventListener('fetch', (event) => {
      const path = event.request.mode === 'navigate' ? '/index.html' : new URL(event.request.url).pathname;
      event.respondWith(kept.then((it) => it.match(path)).then((it) => it ?? fetch(event.request)));
    });`);
  deliver(broken);
  await open({ isBroken: true });
  await until('the old page to be kept', () => alice.evaluate('!!navigator.serviceWorker.controller'));

  deliver(BUILT);
  await visit();
  await until('the new page to be kept', () => isKept(), 30_000);
  await visit();

  await starts();
});
