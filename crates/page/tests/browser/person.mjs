// One person at a browser: finds what they see, clicks and types it.
import fs from 'node:fs';
import path from 'node:path';
import { launch, sleep, until } from './cdp.mjs';

const PLACES = [
  'C:/Program Files/Google/Chrome/Application/chrome.exe',
  'C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe',
  '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome',
  '/usr/bin/google-chrome',
  '/usr/bin/chromium',
];
/** The first time the browser compiles all of it, and what tests are given is large. */
const FIRST_PAGE = 60_000;
const CONTROL_KEY = 2;
const KEYS = { Enter: { windowsVirtualKeyCode: 13, text: '\r' }, Escape: { windowsVirtualKeyCode: 27 }, a: { windowsVirtualKeyCode: 65 } };

/** Keeps what goes over the WebSocket where a test can read it. */
const RECORD_SOCKET = `(() => {
  const Original = WebSocket;
  window.wire = [];
  const note = (way, data) => {
    if (typeof data === 'string') window.wire.push({ way, ...JSON.parse(data) });
  };
  window.WebSocket = class extends Original {
    constructor(...values) {
      super(...values);
      this.addEventListener('message', ({ data }) => note('in', data));
    }
    send(data) {
      note('out', data);
      super.send(data);
    }
  };
})()`;

/** Finds the last visible thing that is called \`name\`, or that a CSS selector matches. */
const FIND = `((name, isSelector) => {
  const isVisible = (element) => {
    const { width, height } = element.getBoundingClientRect();
    return width > 0 && height > 0 && getComputedStyle(element).visibility !== 'hidden';
  };
  if (isSelector) return [...document.querySelectorAll(name)].filter(isVisible).at(-1);
  const labels = (element) => ['aria-label', 'title', 'placeholder'].map((key) => element.getAttribute(key));
  const all = [...document.querySelectorAll('body *')].filter(isVisible);
  return all.findLast((element) => labels(element).includes(name)) ?? all.findLast((element) => element.innerText?.trim() === name);
})`;

export function browserProgram() {
  const program = process.env.CHROME ?? PLACES.find((place) => fs.existsSync(place));
  if (!program) throw new Error('No browser to test with. Name Chrome or Edge in CHROME.');
  return program;
}

/**
 * Opens a browser with a profile of its own. `before` runs in every page before its own scripts.
 * One that `isBroken` is not waited for.
 */
export async function openPerson(name, directory, url, { before, userAgent, isBroken = false } = {}) {
  const browser = await launch({
    executable: browserProgram(),
    profile: path.join(directory, `browser-${name}`),
    prefix: ['--headless=new'],
    args: ['--lang=en-US', '--accept-lang=en-US', '--window-size=1360,860', '--mute-audio'],
  });
  const page = await browser.newPage();
  const requests = [];
  const refused = [];
  browser.connection.on(({ method, params, sessionId }) => {
    if (sessionId !== page.sessionId) return;
    if (method === 'Network.requestWillBeSent') requests.push(`${params.request.method} ${new URL(params.request.url).pathname}`);
    if (method === 'Network.responseReceived' && params.response.status >= 400) refused.push(`${params.response.status} ${new URL(params.response.url).pathname}`);
  });
  await page.send('Network.enable');
  await page.send('Emulation.setDeviceMetricsOverride', { width: 1360, height: 860, deviceScaleFactor: 1, mobile: false });
  await page.send('Page.addScriptToEvaluateOnNewDocument', { source: RECORD_SOCKET });
  if (before) await page.send('Page.addScriptToEvaluateOnNewDocument', { source: `(${before})()` });
  if (userAgent) await page.send('Emulation.setUserAgentOverride', { userAgent });
  await page.send('Page.navigate', { url });
  if (!isBroken) await until(`the page of ${name}`, () => page.evaluate("!!document.querySelector('button, input')"), FIRST_PAGE);

  const locate = async (thing, isSelector) => {
    const find = () => page.evaluate(`(() => {
      const element = ${FIND}(${JSON.stringify(thing)}, ${isSelector});
      if (!element || element.disabled) return null;
      element.scrollIntoView({ block: 'nearest', inline: 'nearest' });
      const { x, y, width, height } = element.getBoundingClientRect();
      return { x: x + width / 2, y: y + height / 2 };
    })()`);
    await until(`${name} to see "${thing}"`, find);
    // Panels slide in, so where it is now may be on its way.
    await sleep(150);
    return until(`${name} to see "${thing}"`, find);
  };
  const mouse = (type, place) => page.send('Input.dispatchMouseEvent', { type, ...place, ...(type === 'mouseMoved' ? {} : { button: 'left', clickCount: 1 }) });
  const point = async (thing, isSelector) => {
    const place = await locate(thing, isSelector);
    await mouse('mouseMoved', { x: place.x + 1, y: place.y });
    await mouse('mouseMoved', place);
    return place;
  };
  const click = async (thing, isSelector = false) => {
    const place = await point(thing, isSelector);
    await mouse('mousePressed', place);
    await mouse('mouseReleased', place);
    await sleep(150);
  };
  const press = async (key, modifiers = 0) => {
    const event = { key, code: key === 'a' ? 'KeyA' : key, modifiers, ...KEYS[key] };
    await page.send('Input.dispatchKeyEvent', { type: 'keyDown', ...event });
    await page.send('Input.dispatchKeyEvent', { type: 'keyUp', ...event });
  };
  const type = (words) => page.send('Input.insertText', { text: words });

  /** Agrees to the terms of Veyvox, which nobody gets past. */
  const agree = async () => {
    await click('I am at least 18 years old and of full legal age where I live.');
    await click('I have read and accept the Terms of Use and the Privacy Policy of Veyvox.');
    await click('Continue');
  };

  return {
    page,
    agree,
    /** What was asked of the server, and what it refused. */
    requests,
    refused,
    click,
    clickOn: (selector) => click(selector, true),
    hover: (thing) => point(thing, false),
    type,
    press,
    selectAll: () => press('a', CONTROL_KEY),
    async say(words) {
      await click('textarea', true);
      await type(words);
      await press('Enter');
    },
    /** Chooses a file where a click on `button` asks for one. */
    async attach(file, button = 'Attach file') {
      await page.send('Page.setInterceptFileChooserDialog', { enabled: true });
      const asked = new Promise((resolve) => {
        browser.connection.on(({ method, params, sessionId }) => {
          if (sessionId === page.sessionId && method === 'Page.fileChooserOpened') resolve(params);
        });
      });
      await click(button);
      const { backendNodeId } = await asked;
      await page.send('DOM.setFileInputFiles', { files: [file], backendNodeId });
    },
    sees: (words, timeout) => until(`${name} to read "${words}"`, () => page.evaluate(`document.body.innerText.includes(${JSON.stringify(words)})`), timeout),
    misses: (words) => until(`"${words}" to go away for ${name}`, () => page.evaluate(`!document.body.innerText.includes(${JSON.stringify(words)})`)),
    times: (words) => page.evaluate(`document.body.innerText.split(${JSON.stringify(words)}).length - 1`),
    address: () => page.evaluate('location.pathname'),
    /** The types of what went over the WebSocket, like `in ready`. */
    wire: () => page.evaluate('window.wire.map(({ way, type }) => `${way} ${type}`)'),
    evaluate: (expression) => page.evaluate(expression),
    close: () => browser.close(),
  };
}
