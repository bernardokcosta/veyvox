/**
 * Lets a game take the mouse for itself. This engine has no window, so its browser refuses
 * that; the window of the app does it instead, and the movements arrive as they always do.
 *
 * Runs in the page of a game before anything of the game does. `grab(isWanted)` tells the
 * app. Returns what takes the mouse away again.
 */
((grab) => {
  let holder = null;
  const fire = (name) => document.dispatchEvent(new Event(name));
  const define = (target, name, value) => Object.defineProperty(target, name, {
    configurable: true, enumerable: true, ...value,
  });

  const release = () => {
    if (holder) {
      holder = null;
      fire('pointerlockchange');
    }
  };

  define(Document.prototype, 'pointerLockElement', { get: () => holder });
  define(ShadowRoot.prototype, 'pointerLockElement', { get: () => null });
  define(Element.prototype, 'requestPointerLock', {
    writable: true,
    async value() {
      if (!this.isConnected || !navigator.userActivation.hasBeenActive) {
        fire('pointerlockerror');
        throw new DOMException('The mouse cannot be taken now.', 'NotAllowedError');
      }
      if (holder !== this) {
        holder = this;
        grab(true);
        // As a browser: the event comes, then the promise is kept.
        fire('pointerlockchange');
      }
    },
  });
  define(Document.prototype, 'exitPointerLock', {
    writable: true,
    value() {
      if (holder) {
        grab(false);
        release();
      }
    },
  });

  // Whoever has the mouse hears everything it does, wherever that would have been.
  const kinds = [
    'pointermove', 'pointerdown', 'pointerup', 'mousemove', 'mousedown', 'mouseup', 'click', 'dblclick',
    'auxclick', 'contextmenu', 'wheel',
  ];
  for (const kind of kinds) {
    window.addEventListener(kind, (event) => {
      if (holder && event.isTrusted && event.target !== holder) {
        event.stopImmediatePropagation();
        const isTaken = !holder.dispatchEvent(new event.constructor(event.type, event));
        if (isTaken) {
          event.preventDefault();
        }
      }
    }, { capture: true, passive: false });
  }
  return release;
})
