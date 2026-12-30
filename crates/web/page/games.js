// Beside `crates/pages/src/page/`, for games in a browser: who has the keyboard, and what a
// game may do with the screen. `crates/web/src/pages/` loads it with the first game.

/** How often a game waits for its keyboard while a menu is open or someone types. */
const CHECK_MS = 200;
/** A script that moves the focus later than this after a click or key does it by itself, not for the person. */
const PERSON_ACTED_MS = 1_000;
/** Menus and dialogs that do not say that they cover the game. */
const PANELS = '[role="dialog"], [role="menu"], [role="listbox"], [aria-haspopup][aria-expanded="true"]';
/** Inputs that take a click and then no keys worth keeping. */
const POINTER_INPUTS = new Set(['range', 'checkbox', 'radio', 'button', 'submit', 'reset', 'file', 'color']);

/** Marks the focus calls of scripts, which tells them from a click, Tab and a screen reader. */
function watchScriptedFocus() {
  const native = HTMLElement.prototype.focus;
  let depth = 0;
  const watched = function focus(options) {
    depth += 1;
    try {
      native.call(this, options);
    } finally {
      depth -= 1;
    }
  };
  HTMLElement.prototype.focus = watched;
  return {
    isActive: () => depth > 0,
    stop: () => {
      if (HTMLElement.prototype.focus === watched) {
        HTMLElement.prototype.focus = native;
      }
    },
  };
}

/** The keyboard belongs to a field of Veyvox. A list counts: moving the focus would close it. */
function isTyping() {
  const element = document.activeElement;
  if (element instanceof HTMLInputElement) {
    return !POINTER_INPUTS.has(element.type);
  }
  return element instanceof HTMLTextAreaElement
    || element instanceof HTMLSelectElement
    || (element instanceof HTMLElement && element.isContentEditable);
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
class Keeper {
  #frame;
  #scripted = watchScriptedFocus();
  #isOver = new AbortController();
  /** The game is on screen, uncovered, and takes the keyboard. */
  #isWanted = false;
  #gameHadFocus;
  #personActedAt = -Infinity;
  #usedPointer = false;
  #isPointerHeld = false;
  #isReturning = false;
  #isAfresh = false;
  #fullscreen = document.fullscreenElement;
  #timer;

  constructor(frame) {
    this.#frame = frame;
    this.#gameHadFocus = document.activeElement === frame;
    const settings = { capture: true, signal: this.#isOver.signal };
    const on = (type, listener) => document.addEventListener(type, listener, settings);
    const onPointerEnd = () => {
      this.#isPointerHeld = false;
      this.#checkSoon();
    };
    on('pointerdown', () => {
      this.#personActedAt = performance.now();
      this.#usedPointer = true;
      this.#isPointerHeld = true;
    });
    on('pointerup', onPointerEnd);
    on('pointercancel', onPointerEnd);
    on('click', () => this.#checkSoon());
    on('keydown', () => {
      this.#personActedAt = performance.now();
      this.#usedPointer = false;
    });
    on('keyup', () => this.#checkSoon());
    on('focusin', ({ target }) => this.#onFocus(target));
    on('fullscreenchange', () => this.#onFullscreen());
    // The only sign of a click into the game: the page loses the focus to the frame.
    window.addEventListener('blur', () => {
      if (document.activeElement === frame) {
        this.#gameHadFocus = true;
      }
    }, { signal: this.#isOver.signal });
  }

  /** Whether the game should have the keyboard as long as nobody writes. */
  want(isWanted) {
    if (this.#isWanted === isWanted) {
      return;
    }
    this.#isWanted = isWanted;
    if (isWanted) {
      this.focus(false);
      // What closes gives the focus to the button that opened it, after this.
      this.#isReturning = true;
      this.#checkSoon();
    }
  }

  /**
   * Gives the game the keyboard, unless something speaks against it. `isAfresh`: a page that
   * replaced another has none, though the frame still counts as focused.
   */
  focus(isAfresh) {
    if (!this.#isPlayable() || isTyping()) {
      return;
    }
    if (isAfresh && document.activeElement === this.#frame) {
      this.#frame.blur();
    }
    this.#frame.focus({ preventScroll: true });
  }

  /** Whether the game hears the keyboard now. */
  hasKeyboard() {
    return document.activeElement === this.#frame && document.hasFocus();
  }

  close() {
    clearTimeout(this.#timer);
    this.#isOver.abort();
    this.#scripted.stop();
  }

  #isPlayable() {
    return this.#isWanted && document.hasFocus();
  }

  /** A dialog's backdrop, whatever opened it: something else is drawn where the game's middle is. */
  #isUnderneath() {
    const { left, top, width, height } = this.#frame.getBoundingClientRect();
    const front = document.elementFromPoint(left + width / 2, top + height / 2);
    return front !== null && front !== this.#frame;
  }

  #hasPanel() {
    return document.querySelector(PANELS) !== null || this.#isUnderneath();
  }

  #check() {
    this.#timer = undefined;
    if (!this.#isPlayable()) {
      return;
    }
    const active = document.activeElement;
    if (active === this.#frame && !this.#isAfresh) {
      this.#isReturning = false;
      return;
    }
    if (this.#hasPanel()) {
      this.#isReturning = true;
    } else if (this.#mayReturn(active)) {
      const isAfresh = this.#isAfresh;
      this.#isReturning = false;
      this.#isAfresh = false;
      this.focus(isAfresh);
      return;
    }
    this.#checkIn(CHECK_MS);
  }

  #mayReturn(active) {
    const isBusy = this.#isPointerHeld || isTyping() || getSelection()?.isCollapsed === false;
    const isNobodys = !active || active === document.body;
    return !isBusy && (this.#isReturning || this.#isAfresh || this.#usedPointer || isNobodys);
  }

  /** After the interface has put away what the event closed. */
  #checkSoon() {
    this.#checkIn(0);
  }

  #checkIn(ms) {
    clearTimeout(this.#timer);
    this.#timer = setTimeout(() => this.#check(), ms);
  }

  #onFocus(target) {
    if (target === this.#frame) {
      this.#gameHadFocus = true;
      return;
    }
    const personActed = performance.now() - this.#personActedAt <= PERSON_ACTED_MS;
    if (this.#scripted.isActive()) {
      if (this.#gameHadFocus && !personActed && this.#isPlayable() && !this.#hasPanel()) {
        this.#frame.focus({ preventScroll: true });
        return;
      }
    } else if (!this.#isPointerHeld && !personActed) {
      // Tab out of the game, whose keys this page never sees, or a screen reader.
      this.#usedPointer = false;
    }
    this.#gameHadFocus = false;
    this.#checkSoon();
  }

  #onFullscreen() {
    // The game's own fullscreen moves nothing, and a refocus would cost it held keys.
    const isOwn = [document.fullscreenElement, this.#fullscreen].includes(this.#frame);
    this.#fullscreen = document.fullscreenElement;
    if (isOwn || !(this.#gameHadFocus || this.#usedPointer)) {
      return;
    }
    this.#isAfresh = true;
    // Not at once: the browser drops the focus of what moved a moment later.
    this.#checkIn(CHECK_MS);
  }
}

/**
 * Gives a game the screen as it wants it, as far as this browser can: all of it, held in some
 * way, and never dark. That the app hides its own bars is what always works, so it counts as
 * having the whole screen. `onChange` hears what is in effect.
 */
class Presenter {
  #onChange;
  #wanted = { immersive: false, orientation: 'any', keepAwake: false };
  #applied = { immersive: false, orientation: 'any', keepAwake: false };
  #isFull = false;
  #lock = null;

  constructor(onChange) {
    this.#onChange = onChange;
    document.addEventListener('fullscreenchange', () => {
      if (this.#isFull && !document.fullscreenElement) {
        // Somebody left it, so they want what it covers.
        this.#isFull = false;
        this.#wanted = { ...this.#wanted, immersive: false };
        this.#apply({ immersive: false, orientation: 'any' });
      }
    });
    // The browser lets go of it with the page, so it is asked for again on return.
    document.addEventListener('visibilitychange', () => void this.#holdAwake());
  }

  present(wanted) {
    const before = this.#wanted;
    this.#wanted = wanted;
    if (wanted.keepAwake !== before.keepAwake) {
      void this.#holdAwake();
    }
    if (wanted.immersive !== before.immersive) {
      void this.#fill(wanted.immersive);
    } else if (wanted.orientation !== before.orientation) {
      void this.#turn();
    }
  }

  #apply(change) {
    this.#applied = { ...this.#applied, ...change };
    this.#onChange(this.#applied);
  }

  async #fill(isWanted) {
    if (!isWanted) {
      this.#apply({ immersive: false });
      void this.#turn();
      if (this.#isFull) {
        this.#isFull = false;
        await document.exitFullscreen().catch(() => {});
      }
      return;
    }
    this.#apply({ immersive: true });
    if (document.fullscreenElement) {
      return;
    }
    try {
      await document.documentElement.requestFullscreen({ navigationUI: 'hide' });
    } catch {
      // Nobody just pressed anything, or a browser without it.
      return;
    }
    if (!this.#wanted.immersive) {
      await document.exitFullscreen().catch(() => {});
      return;
    }
    this.#isFull = true;
    void this.#turn();
  }

  /** Browsers turn the screen only for a page that fills it. */
  async #turn() {
    const { immersive, orientation } = this.#wanted;
    const isWanted = immersive && this.#isFull && orientation !== 'any';
    const { orientation: screenOrientation } = screen;
    if (!isWanted) {
      if (this.#applied.orientation !== 'any') {
        screenOrientation.unlock();
        this.#apply({ orientation: 'any' });
      }
      return;
    }
    try {
      await screenOrientation.lock(orientation);
    } catch {
      return;
    }
    if (this.#wanted.immersive && this.#wanted.orientation === orientation) {
      this.#apply({ orientation });
    }
  }

  async #holdAwake() {
    if (!this.#wanted.keepAwake) {
      const lock = this.#lock;
      this.#lock = null;
      await lock?.release();
      if (this.#applied.keepAwake) {
        this.#apply({ keepAwake: false });
      }
      return;
    }
    const isHeld = this.#lock?.released === false;
    if (!('wakeLock' in navigator) || document.visibilityState !== 'visible' || isHeld) {
      return;
    }
    let lock;
    try {
      lock = await navigator.wakeLock.request('screen');
    } catch {
      return;
    }
    if (!this.#wanted.keepAwake || this.#lock?.released === false) {
      await lock.release();
      return;
    }
    this.#lock = lock;
    if (!this.#applied.keepAwake) {
      this.#apply({ keepAwake: true });
    }
  }
}

/**
 * Keeps the frame of a game where the interface has its place. A frame that is moved to
 * another part of the page starts over, so it lies above the page and follows.
 */
class Follower {
  #slot;
  #host;
  #isOver = new AbortController();
  #sizes = new ResizeObserver(() => this.#follow());
  #frame = null;

  constructor(slot, host) {
    this.#slot = slot;
    this.#host = host;
    // Any list that scrolls reports here, many times a picture. Measuring lays the page out,
    // so once before it is drawn is enough.
    const soon = () => {
      this.#frame ??= requestAnimationFrame(() => {
        this.#frame = null;
        this.#follow();
      });
    };
    this.#sizes.observe(slot);
    addEventListener('resize', soon, { signal: this.#isOver.signal });
    addEventListener('scroll', soon, { capture: true, signal: this.#isOver.signal });
    this.#follow();
  }

  close() {
    this.#isOver.abort();
    this.#sizes.disconnect();
    if (this.#frame !== null) {
      cancelAnimationFrame(this.#frame);
    }
  }

  #follow() {
    // What is measured is in pixels of the window, and a style in those of the interface.
    const scale = Number(document.documentElement.style.zoom) || 1;
    const place = this.#slot.getBoundingClientRect();
    for (const side of ['left', 'top', 'width', 'height']) {
      this.#host.style[side] = `${place[side] / scale}px`;
    }
  }
}

globalThis.veyvoxGames = { Bridge, Follower, Keeper, Presenter };
