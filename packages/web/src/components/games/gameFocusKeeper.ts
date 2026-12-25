/** How often a game waits for its keyboard while a menu is open or someone types. */
const CHECK_MS = 200;
/** A script that moves the focus later than this after a click or key does it by itself, not for the person. */
const PERSON_ACTED_MS = 1_000;
/** Menus and dialogs outside the stores that say the game is covered. */
const PANELS = '[role="dialog"], [role="menu"], [role="listbox"], [aria-haspopup][aria-expanded="true"]';
/** Marks the focus calls of scripts, which tells them from a click, Tab and a screen reader. */
function watchScriptedFocus(): { active: () => boolean; stop: () => void } {
  // Read back only to be called on its element and put back below.
  // eslint-disable-next-line @typescript-eslint/unbound-method
  const native = HTMLElement.prototype.focus;
  let depth = 0;
  const watched = function focus(this: HTMLElement, options?: FocusOptions): void {
    depth += 1;
    try { native.call(this, options); } finally { depth -= 1; }
  };
  HTMLElement.prototype.focus = watched;
  return {
    active: () => depth > 0,
    stop: () => { if (HTMLElement.prototype.focus === watched) HTMLElement.prototype.focus = native; },
  };
}

/** Inputs that take a click and then no keys worth keeping. */
const POINTER_INPUTS = new Set(['range', 'checkbox', 'radio', 'button', 'submit', 'reset', 'file', 'color']);

/** The keyboard belongs to a field of Veyvox. A list counts: moving the focus would close it. */
export function isTyping(): boolean {
  const element = document.activeElement;
  if (element instanceof HTMLInputElement) return !POINTER_INPUTS.has(element.type);
  return element instanceof HTMLTextAreaElement
    || element instanceof HTMLSelectElement
    || (element instanceof HTMLElement && element.isContentEditable);
}

export interface GameFocusKeeperOptions {
  iframe: HTMLIFrameElement;
  /** The game is on screen, uncovered, in the window in front. */
  isPlayable: () => boolean;
  /**
   * Gives the game the keyboard, unless something speaks against it. `afresh`
   * also when the iframe already counts as focused.
   */
  focusGame: (afresh: boolean) => void;
}

export interface GameFocusKeeper {
  /** What covered the game is gone: the keyboard goes back, also from the button that opened it. */
  returnFocus: () => void;
  stop: () => void;
}

/**
 * Keeps the keyboard with the game somebody is playing.
 *
 * - A field or button that a script focuses by itself does not get it. Tab and a
 *   screen reader do leave the game.
 * - A click on one of Veyvox's buttons leaves the focus there, where the next
 *   Space would press it again; the game gets it back once the click is over
 *   and no menu or dialog it opened is left.
 * - Entering and leaving fullscreen moves the game in the page, which takes its
 *   keyboard. (The browser also frees a locked pointer then; only a click in the
 *   game can lock it again.)
 * - Whoever types, or walks the page with Tab, keeps it.
 */
export function keepGameFocus({ iframe, isPlayable, focusGame }: GameFocusKeeperOptions): GameFocusKeeper {
  const scriptedFocus = watchScriptedFocus();
  let gameHadFocus = document.activeElement === iframe;
  let personActedAt = -Infinity;
  let usedPointer = false;
  let pointerHeld = false;
  let returning = false;
  let afresh = false;
  let fullscreen = document.fullscreenElement;
  let timer: number | undefined;

  /** A dialog's backdrop, whatever opened it: something else is drawn where the game's middle is. */
  const isUnderneath = () => {
    const { left, top, width, height } = iframe.getBoundingClientRect();
    const front = document.elementFromPoint?.(left + width / 2, top + height / 2);
    return !!front && front !== iframe;
  };
  const hasPanel = () => document.querySelector(PANELS) !== null || isUnderneath();

  const check = () => {
    timer = undefined;
    if (!isPlayable()) return;
    const active = document.activeElement;
    if (active === iframe && !afresh) {
      returning = false;
      return;
    }
    if (hasPanel()) returning = true;
    else if (!pointerHeld && !isTyping() && (window.getSelection()?.isCollapsed ?? true)
      && (returning || afresh || usedPointer || !active || active === document.body)) {
      const again = afresh;
      returning = false;
      afresh = false;
      focusGame(again);
      return;
    }
    timer = window.setTimeout(check, CHECK_MS);
  };
  /** After React has put away what the event closed. */
  const checkSoon = () => {
    window.clearTimeout(timer);
    timer = window.setTimeout(check, 0);
  };

  const onPointerDown = () => {
    personActedAt = performance.now();
    usedPointer = true;
    pointerHeld = true;
  };
  const onPointerEnd = () => {
    pointerHeld = false;
    checkSoon();
  };
  const onKeyDown = () => {
    personActedAt = performance.now();
    usedPointer = false;
  };
  const onFocusIn = (event: FocusEvent) => {
    if (event.target === iframe) {
      gameHadFocus = true;
      return;
    }
    const personActed = performance.now() - personActedAt <= PERSON_ACTED_MS;
    if (scriptedFocus.active()) {
      if (gameHadFocus && !personActed && isPlayable() && !hasPanel()) {
        iframe.focus({ preventScroll: true });
        return;
      }
    } else if (!pointerHeld && !personActed) {
      // Tab out of the game, whose keys this page never sees, or a screen reader.
      usedPointer = false;
    }
    gameHadFocus = false;
    checkSoon();
  };
  const onFullscreenChange = () => {
    // The game's own fullscreen moves nothing, and a refocus would cost it held keys.
    const isOwn = document.fullscreenElement === iframe || fullscreen === iframe;
    fullscreen = document.fullscreenElement;
    if (isOwn || !(gameHadFocus || usedPointer)) return;
    afresh = true;
    // Not at once: the browser drops the focus of what moved a moment later.
    window.clearTimeout(timer);
    timer = window.setTimeout(check, CHECK_MS);
  };
  /** The only sign of a click into the game: the page loses the focus to the iframe. */
  const onWindowBlur = () => {
    if (document.activeElement === iframe) gameHadFocus = true;
  };

  const listeners = [
    ['pointerdown', onPointerDown], ['pointerup', onPointerEnd], ['pointercancel', onPointerEnd], ['click', checkSoon],
    ['keydown', onKeyDown], ['keyup', checkSoon], ['focusin', onFocusIn],
    ['fullscreenchange', onFullscreenChange],
  ] as [string, EventListener][];
  for (const [type, listener] of listeners) document.addEventListener(type, listener, true);
  window.addEventListener('blur', onWindowBlur);

  return {
    returnFocus: () => {
      returning = true;
      checkSoon();
    },
    stop: () => {
      window.clearTimeout(timer);
      scriptedFocus.stop();
      for (const [type, listener] of listeners) document.removeEventListener(type, listener, true);
      window.removeEventListener('blur', onWindowBlur);
    },
  };
}
