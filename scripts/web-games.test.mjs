// What stands beside a game in a browser (crates/web/page/games.js): who has the keyboard, and
// what the game may do with the screen.
import assert from 'node:assert/strict';
import fs from 'node:fs/promises';
import { afterEach, beforeEach, describe, test } from 'node:test';
import { JSDOM } from 'jsdom';

const SOURCE = await fs.readFile(new URL('../crates/web/page/games.js', import.meta.url), 'utf8');
/** Stands beside it in the page, and has tests of its own. */
const BRIDGE = 'class Bridge {}\n';

let window;
let document;
let now;
let timers;

function wait(ms) {
  const end = now + ms;
  for (;;) {
    const due = [...timers].filter(([, timer]) => timer.at <= end).sort((a, b) => a[1].at - b[1].at)[0];
    if (!due) {
      break;
    }
    timers.delete(due[0]);
    now = due[1].at;
    due[1].run();
  }
  now = end;
}

const settle = () => new Promise((resolve) => setImmediate(resolve));

beforeEach(() => {
  ({ window } = new JSDOM('<!DOCTYPE html>', { runScripts: 'outside-only', pretendToBeVisual: true }));
  ({ document } = window);
  now = 10_000;
  timers = new Map();
  let last = 0;
  window.setTimeout = (run, ms = 0) => {
    last += 1;
    timers.set(last, { run, at: now + ms });
    return last;
  };
  window.clearTimeout = (id) => timers.delete(id);
  window.performance.now = () => now;
  document.hasFocus = () => true;
  document.elementFromPoint = () => null;
  window.eval(BRIDGE + SOURCE);
});

afterEach(() => window.close());

describe('the keyboard', () => {
  let frame;
  let button;
  let field;
  let keeper;
  let nativeFocus;

  const add = (tag) => document.body.appendChild(document.createElement(tag));
  /** The browser's own way to move the focus, as for Tab: no script calls `focus()`. */
  const browserFocus = (element) => nativeFocus.call(element);
  const tell = (type) => document.dispatchEvent(new window.Event(type));
  const press = (key) => document.dispatchEvent(new window.KeyboardEvent('keydown', { key }));
  const click = (element) => {
    tell('pointerdown');
    browserFocus(element);
    tell('pointerup');
    element.click();
  };
  const has = (element) => assert.equal(document.activeElement, element);

  beforeEach(() => {
    nativeFocus = window.HTMLElement.prototype.focus;
    frame = add('iframe');
    button = add('button');
    field = add('input');
    frame.focus();
    keeper = new window.veyvoxGames.Keeper(frame);
    keeper.want(true);
    wait(5_000);
  });

  test('stays with the game when a script focuses a field or a button by itself', () => {
    field.focus();
    has(frame);
    button.focus();
    has(frame);
  });

  test('goes to the field a click or a key opened', () => {
    press('k');
    field.focus();
    wait(10_000);
    has(field);
  });

  test('leaves with Tab or a screen reader, whose keys only the game sees, and stays away', () => {
    click(button);
    wait(5_000);
    has(frame);
    browserFocus(button);
    wait(10_000);
    has(button);
  });

  test('is left alone while the game does not want it', () => {
    keeper.want(false);
    field.focus();
    wait(1_000);
    has(field);
  });

  test('comes back after a click on one of the buttons around the game', () => {
    click(button);
    wait(0);
    has(frame);
  });

  test('waits for the menu that the click opened', () => {
    const menu = add('div');
    menu.setAttribute('role', 'menu');
    click(button);
    wait(2_000);
    has(button);
    menu.remove();
    wait(200);
    has(frame);
  });

  test('waits for a dialog over the game that says nothing about itself', () => {
    let front = add('div');
    document.elementFromPoint = () => front;
    click(button);
    wait(2_000);
    field.focus();
    has(field);
    field.blur();
    wait(2_000);
    has(document.body);
    front = frame;
    wait(200);
    has(frame);
  });

  test('does not come back under a held pointer', () => {
    tell('pointerdown');
    button.focus();
    wait(2_000);
    has(button);
    tell('pointerup');
    wait(0);
    has(frame);
  });

  test('comes back after a closed dialog, though its button got the focus', () => {
    keeper.want(false);
    press('Escape');
    keeper.want(true);
    button.focus();
    wait(0);
    has(frame);
  });

  test('is never taken from someone typing, and waits until they are done', () => {
    click(field);
    keeper.want(false);
    keeper.want(true);
    wait(5_000);
    has(field);
    field.blur();
    wait(200);
    has(frame);
  });

  test('stays with whoever walks the page with Tab', () => {
    press('Tab');
    button.focus();
    wait(5_000);
    has(button);
  });

  test('is given afresh after the whole screen, where the frame still looks focused', () => {
    let blurs = 0;
    const { blur } = frame;
    frame.blur = () => {
      blurs += 1;
      blur.call(frame);
    };
    tell('fullscreenchange');
    assert.equal(blurs, 0);
    wait(200);
    assert.equal(blurs, 1);
    has(frame);
  });

  test('is left alone by a game that fills the screen itself', () => {
    let blurs = 0;
    const { blur } = frame;
    frame.blur = () => {
      blurs += 1;
      blur.call(frame);
    };
    for (const element of [frame, null]) {
      Object.defineProperty(document, 'fullscreenElement', { configurable: true, get: () => element });
      tell('fullscreenchange');
      wait(1_000);
    }
    assert.equal(blurs, 0);
  });

  test('is nobody\'s business once the game is over', () => {
    keeper.close();
    assert.equal(window.HTMLElement.prototype.focus, nativeFocus);
    click(button);
    wait(5_000);
    has(button);
  });

  test('only fields that take text count as typing', () => {
    field.type = 'range';
    click(field);
    wait(200);
    has(frame);
    field.type = 'text';
    click(field);
    wait(5_000);
    has(field);
  });
});

describe('the screen', () => {
  const NONE = { immersive: false, orientation: 'any', keepAwake: false };
  const ALL = { immersive: true, orientation: 'landscape', keepAwake: true };
  let fullscreen;
  let calls;
  let refuses;
  let applied;
  let presenter;

  const setFullscreen = (element) => {
    fullscreen = element;
    document.dispatchEvent(new window.Event('fullscreenchange'));
  };
  const answer = async (name, value) => {
    calls.push(name);
    if (refuses.has(name)) {
      throw new TypeError('refused');
    }
    return value;
  };

  beforeEach(() => {
    fullscreen = null;
    calls = [];
    refuses = new Set();
    applied = NONE;
    const set = (target, name, value) => Object.defineProperty(target, name, { configurable: true, value });
    Object.defineProperty(document, 'fullscreenElement', { configurable: true, get: () => fullscreen });
    set(document.documentElement, 'requestFullscreen', async () => {
      await answer('fill');
      setFullscreen(document.documentElement);
    });
    set(document, 'exitFullscreen', async () => {
      calls.push('leave');
      setFullscreen(null);
    });
    set(window.screen, 'orientation', {
      lock: (way) => answer(`turn ${way}`),
      unlock: () => calls.push('unlock'),
    });
    set(window.navigator, 'wakeLock', {
      request: async () => answer('wake', { released: false, release: async () => calls.push('sleep') }),
    });
    presenter = new window.veyvoxGames.Presenter((now_) => { applied = { ...now_ }; });
  });

  test('is given to a game as it wants it, and taken back', async () => {
    presenter.present(ALL);
    await settle();
    assert.ok(calls.includes('turn landscape'));
    assert.deepEqual(applied, ALL);

    presenter.present(NONE);
    await settle();
    assert.deepEqual(calls.filter((it) => ['leave', 'unlock', 'sleep'].includes(it)).sort(), ['leave', 'sleep', 'unlock']);
    assert.deepEqual(applied, NONE);
  });

  test('is without the bars of the app also where the browser refuses the rest', async () => {
    refuses = new Set(['fill', 'wake']);
    presenter.present(ALL);
    await settle();
    assert.deepEqual(applied, { ...NONE, immersive: true });
  });

  test('is not the game\'s any more when somebody leaves it, until it is asked for again', async () => {
    presenter.present(ALL);
    await settle();
    setFullscreen(null);
    assert.equal(applied.immersive, false);
    assert.equal(applied.orientation, 'any');

    presenter.present({ ...NONE, keepAwake: true });
    presenter.present(ALL);
    await settle();
    assert.deepEqual(applied, ALL);
    assert.equal(calls.filter((it) => it === 'fill').length, 2);
  });

  test('only stays on for a game that wants no more', async () => {
    presenter.present({ ...NONE, keepAwake: true });
    await settle();
    assert.deepEqual(calls, ['wake']);
    assert.deepEqual(applied, { ...NONE, keepAwake: true });
  });
});
