/**
 * True on a phone or tablet, where a finger is the main pointer. A laptop with
 * a touchscreen has a mouse or trackpad first and is not one of these. Layout
 * size is a separate question (`isMobileViewport`).
 *
 * The media query alone misses Android devices that take a stylus, such as
 * Samsung tablets: they report a fine pointer that hovers.
 */
export function isTouchFirst(): boolean {
  if (typeof window.matchMedia === 'function' && window.matchMedia('(pointer: coarse)')?.matches) return true;
  return /Android/.test(navigator.userAgent) && navigator.maxTouchPoints > 0;
}

/**
 * Keeps `data-touch` on the root element, which the `touch:` variant
 * (`tailwind.config.js`) and `globals.css` read. A tablet gains or loses a
 * mouse while the app runs, so it follows the query. Returns a cleanup.
 */
export function initializeTouchInput(): () => void {
  const apply = () => { document.documentElement.toggleAttribute('data-touch', isTouchFirst()); };
  apply();
  const query = typeof window.matchMedia === 'function' ? window.matchMedia('(pointer: coarse)') : undefined;
  query?.addEventListener?.('change', apply);
  return () => query?.removeEventListener?.('change', apply);
}
