import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { isTyping, keepGameFocus, type GameFocusKeeper } from './gameFocusKeeper';

let iframe: HTMLIFrameElement;
let button: HTMLButtonElement;
let field: HTMLInputElement;
let playable: boolean;
let focusGame: ReturnType<typeof vi.fn<(afresh: boolean) => void>>;
let keeper: GameFocusKeeper;
const nativeFocus = HTMLElement.prototype.focus;
/** The browser's own way to move the focus, as for Tab: no script calls `focus()`. */
const browserFocus = (element: HTMLElement) => { nativeFocus.call(element); };

function add<T extends keyof HTMLElementTagNameMap>(tag: T): HTMLElementTagNameMap[T] {
  return document.body.appendChild(document.createElement(tag));
}

function pointer(type: string) {
  document.dispatchEvent(new Event(type));
}

function click(element: HTMLElement) {
  pointer('pointerdown');
  browserFocus(element);
  pointer('pointerup');
  element.click();
}

beforeEach(() => {
  vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout', 'performance'] });
  iframe = add('iframe');
  button = add('button');
  field = add('input');
  playable = true;
  focusGame = vi.fn(() => iframe.focus());
  iframe.focus();
  keeper = keepGameFocus({ iframe, isPlayable: () => playable, focusGame });
  vi.advanceTimersByTime(5_000);
});

afterEach(() => {
  keeper.stop();
  document.body.replaceChildren();
  vi.useRealTimers();
});

describe('focus nobody asked for', () => {
  it('stays with the game when Veyvox focuses a field or a button by itself', () => {
    field.focus();
    expect(document.activeElement).toBe(iframe);
    button.focus();
    expect(document.activeElement).toBe(iframe);
  });

  it('goes to the field a click or a key opened', () => {
    document.dispatchEvent(new KeyboardEvent('keydown', { key: 'k', ctrlKey: true }));
    field.focus();
    vi.advanceTimersByTime(10_000);
    expect(document.activeElement).toBe(field);
  });

  it('leaves with Tab or a screen reader, whose keys only the game sees, and stays away', () => {
    click(button);
    vi.advanceTimersByTime(5_000);
    expect(document.activeElement).toBe(iframe);
    browserFocus(button);
    vi.advanceTimersByTime(10_000);
    expect(document.activeElement).toBe(button);
  });

  it('is left alone while the game is covered', () => {
    playable = false;
    field.focus();
    vi.advanceTimersByTime(1_000);
    expect(document.activeElement).toBe(field);
  });
});

describe('giving the keyboard back', () => {
  it('follows a click on one of the buttons around the game', () => {
    click(button);
    vi.advanceTimersByTime(0);
    expect(document.activeElement).toBe(iframe);
  });

  it('waits for the menu that the click opened', () => {
    const menu = add('div');
    menu.setAttribute('role', 'menu');
    click(button);
    vi.advanceTimersByTime(2_000);
    expect(focusGame).not.toHaveBeenCalled();
    menu.remove();
    vi.advanceTimersByTime(200);
    expect(document.activeElement).toBe(iframe);
  });

  it('waits for a dialog over the game that says nothing about itself', () => {
    let front: Element = add('div');
    Object.assign(document, { elementFromPoint: () => front });
    click(button);
    vi.advanceTimersByTime(2_000);
    field.focus();
    expect(document.activeElement).toBe(field);
    field.blur();
    vi.advanceTimersByTime(2_000);
    expect(focusGame).not.toHaveBeenCalled();
    front = iframe;
    vi.advanceTimersByTime(200);
    expect(document.activeElement).toBe(iframe);
    Reflect.deleteProperty(document, 'elementFromPoint');
  });

  it('does not happen under a held pointer', () => {
    pointer('pointerdown');
    button.focus();
    vi.advanceTimersByTime(2_000);
    expect(focusGame).not.toHaveBeenCalled();
    pointer('pointerup');
    vi.advanceTimersByTime(0);
    expect(focusGame).toHaveBeenCalledTimes(1);
  });

  it('follows a closed panel, though its button got the focus back', () => {
    document.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape' }));
    keeper.returnFocus();
    button.focus();
    vi.advanceTimersByTime(0);
    expect(document.activeElement).toBe(iframe);
  });

  it('never takes it from someone typing, and waits until they are done', () => {
    click(field);
    keeper.returnFocus();
    vi.advanceTimersByTime(5_000);
    expect(document.activeElement).toBe(field);
    field.blur();
    vi.advanceTimersByTime(200);
    expect(document.activeElement).toBe(iframe);
  });

  it('leaves whoever walks the page with Tab where they are', () => {
    document.dispatchEvent(new KeyboardEvent('keydown', { key: 'Tab' }));
    button.focus();
    vi.advanceTimersByTime(5_000);
    expect(document.activeElement).toBe(button);
  });

  it('happens afresh after fullscreen, where the iframe still looks focused', () => {
    document.dispatchEvent(new Event('fullscreenchange'));
    expect(focusGame).not.toHaveBeenCalled();
    vi.advanceTimersByTime(200);
    expect(focusGame.mock.calls).toEqual([[true]]);
  });

  it('leaves a game alone that goes in and out of fullscreen itself', () => {
    const setFullscreen = (element: Element | null) => {
      Object.defineProperty(document, 'fullscreenElement', { configurable: true, get: () => element });
      document.dispatchEvent(new Event('fullscreenchange'));
      vi.advanceTimersByTime(1_000);
    };
    setFullscreen(iframe);
    setFullscreen(null);
    expect(focusGame).not.toHaveBeenCalled();
    Reflect.deleteProperty(document, 'fullscreenElement');
  });

  it('ends with the game', () => {
    keeper.stop();
    expect(HTMLElement.prototype.focus).toBe(nativeFocus);
    click(button);
    vi.advanceTimersByTime(5_000);
    expect(document.activeElement).toBe(button);
  });
});

it('counts only fields that take text, and lists, as typing', () => {
  field.type = 'range';
  document.dispatchEvent(new KeyboardEvent('keydown'));
  field.focus();
  expect(isTyping()).toBe(false);
  field.type = 'text';
  expect(isTyping()).toBe(true);
});
