// The little of the DevTools protocol that these tests and the benchmarks need, on Node's
// own WebSocket.
import { spawn } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';

/** A computer that does other things too takes its time to open a browser. */
const STARTS_WITHIN = 45_000;

export const sleep = (ms) => new Promise((resolve) => { setTimeout(resolve, ms); });

export async function until(what, check, timeout = 10_000) {
  const end = Date.now() + timeout;
  let last;
  while (Date.now() < end) {
    try {
      const value = await check();
      if (value) return value;
    } catch (error) { last = error; }
    await sleep(150);
  }
  throw new Error(`Timed out waiting for ${what}${last ? `: ${last.message}` : ''}`);
}

/** Ends a program with this one, whatever a test left open. */
export function endWithUs(child) {
  const end = () => child.kill();
  process.once('exit', end);
  child.once('exit', () => process.off('exit', end));
  return child;
}

/** One connection for the whole browser; every page and isolated frame is a session on it. */
class Connection {
  #next = 1;
  #waiting = new Map();
  #listeners = new Set();

  constructor(socket) {
    this.socket = socket;
    socket.onmessage = ({ data }) => {
      const message = JSON.parse(data);
      const waiting = this.#waiting.get(message.id);
      if (waiting) {
        this.#waiting.delete(message.id);
        if (message.error) waiting.reject(new Error(`${waiting.method}: ${message.error.message}`));
        else waiting.resolve(message.result);
      } else if (message.method) for (const listener of this.#listeners) listener(message);
    };
    socket.onclose = () => {
      for (const { reject, method } of this.#waiting.values()) reject(new Error(`${method}: the browser went away`));
      this.#waiting.clear();
    };
  }

  static async open(url) {
    const socket = new WebSocket(url);
    await new Promise((resolve, reject) => { socket.onopen = resolve; socket.onerror = () => reject(new Error(`No answer from ${url}`)); });
    return new Connection(socket);
  }

  send(method, params = {}, sessionId = undefined) {
    const id = this.#next++;
    return new Promise((resolve, reject) => {
      this.#waiting.set(id, { resolve, reject, method });
      this.socket.send(JSON.stringify({ id, method, params, sessionId }));
    });
  }

  on(listener) { this.#listeners.add(listener); }
}

export class Page {
  /** Sessions of this page's isolated frames. A frame that shares the page's process is not here. */
  isolatedFrames = new Set();
  /** Execution contexts of this page and of the frames that share its process. */
  contexts = new Map();
  errors = [];

  constructor(connection, sessionId, targetId) {
    Object.assign(this, { connection, sessionId, targetId });
    connection.on(({ method, params, sessionId: from }) => {
      if (from === sessionId && method === 'Target.attachedToTarget') {
        const { targetInfo, sessionId: child } = params;
        if (targetInfo.type === 'iframe') {
          this.isolatedFrames.add(child);
          void connection.send('Runtime.enable', {}, child).catch(() => {});
        }
      } else if (from === sessionId && method === 'Runtime.executionContextCreated') {
        this.contexts.set(params.context.id, params.context);
      } else if (from === sessionId && method === 'Runtime.executionContextDestroyed') {
        this.contexts.delete(params.executionContextId);
      } else if (from === sessionId && method === 'Runtime.exceptionThrown') {
        this.errors.push(params.exceptionDetails.exception?.description ?? params.exceptionDetails.text);
      }
    });
  }

  send(method, params) { return this.connection.send(method, params, this.sessionId); }

  async evaluate(expression, sessionId = this.sessionId, contextId = undefined) {
    const { result, exceptionDetails } = await this.connection.send('Runtime.evaluate', {
      expression, contextId, awaitPromise: true, returnByValue: true, userGesture: true,
    }, sessionId);
    if (exceptionDetails) throw new Error(exceptionDetails.exception?.description ?? exceptionDetails.text);
    return result.value;
  }

  /** Runs in the game's own page, whichever process it is in. */
  async evaluateInGame(expression) {
    const [session, context] = await this.#findGame();
    return this.evaluate(expression, session, context);
  }

  async #findGame() {
    const places = [
      ...[...this.isolatedFrames].map((session) => [session, undefined]),
      ...[...this.contexts.keys()].map((context) => [this.sessionId, context]),
    ];
    for (const place of places) {
      const isGame = await this.evaluate("location.pathname.startsWith('/api/games/')", ...place).catch(() => false);
      if (isGame) return place;
    }
    throw new Error('The game is not open');
  }

  /** Clicks the first visible button whose text, label or title is, or starts with, `name`. */
  click(name, timeout = 10_000) {
    return until(`button "${name}"`, () => this.evaluate(`(() => {
      const wanted = ${JSON.stringify(name)};
      const named = (element) => [element.getAttribute('aria-label'), element.title, element.textContent].some((text) => text?.trim().startsWith(wanted));
      const button = [...document.querySelectorAll('button, [role=button]')]
        .find((element) => !element.disabled && element.getClientRects().length > 0 && named(element));
      button?.click();
      return !!button;
    })()`), timeout);
  }

  async screenshot(file) {
    const { data } = await this.send('Page.captureScreenshot', { format: 'png' });
    fs.writeFileSync(file, Buffer.from(data, 'base64'));
  }
}

export async function launch({ executable, profile, args = [], prefix = [], env = process.env }) {
  fs.mkdirSync(profile, { recursive: true });
  const child = endWithUs(spawn(executable, [
    ...prefix, `--user-data-dir=${profile}`, '--remote-debugging-port=0', '--no-first-run', '--no-default-browser-check',
    '--use-fake-ui-for-media-stream', '--use-fake-device-for-media-stream', '--autoplay-policy=no-user-gesture-required', ...args,
  ], { stdio: 'ignore', env }));
  const portFile = path.join(profile, 'DevToolsActivePort');
  const [port, browserPath] = await until('the browser', () => {
    const lines = fs.readFileSync(portFile, 'utf8').split('\n');
    return lines.length > 1 && lines;
  }, STARTS_WITHIN);
  const connection = await Connection.open(`ws://127.0.0.1:${port}${browserPath}`);
  const attach = async (targetId) => {
    const { sessionId } = await connection.send('Target.attachToTarget', { targetId, flatten: true });
    const page = new Page(connection, sessionId, targetId);
    await page.send('Target.setAutoAttach', { autoAttach: true, waitForDebuggerOnStart: false, flatten: true });
    await Promise.all([page.send('Page.enable'), page.send('Runtime.enable'), page.send('Performance.enable')]);
    return page;
  };
  return {
    connection,
    /** `options` go to `Target.createTarget`, such as a browser context. */
    newPage: async (options = {}) => attach((await connection.send('Target.createTarget', { url: 'about:blank', ...options })).targetId),
    firstPage: async () => attach((await until('a window', async () =>
      (await connection.send('Target.getTargets')).targetInfos.find((target) => target.type === 'page'))).targetId),
    async close() {
      await Promise.race([connection.send('Browser.close').catch(() => {}), sleep(3000)]);
      await Promise.race([new Promise((resolve) => { if (child.exitCode === null) child.once('exit', resolve); else resolve(); }), sleep(3000)]);
      if (child.exitCode === null) child.kill();
    },
  };
}
