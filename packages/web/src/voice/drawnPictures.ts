import type { Source } from '@veyvox/shared/src/protocol';

type Picture = Extract<Source, 'camera' | 'screen'>;
type Key = `${Picture}:${string}`;

/**
 * How large each picture of somebody is on this screen, in device pixels on its longer
 * side. The server sends the size that fits: a tile in a corner does not cost the
 * connection what a full screen does.
 */
const drawn = new Map<Key, Map<Element, number>>();
const listeners = new Set<() => void>();

function changed(): void {
  for (const listener of [...listeners]) {
    listener();
  }
}

export function onDrawnChange(listener: () => void): () => void {
  listeners.add(listener);
  return () => listeners.delete(listener);
}

/** Where it is drawn largest; null if nowhere. */
export function drawnSize(userId: string, source: Picture): number | null {
  const sizes = drawn.get(`${source}:${userId}`);
  return sizes?.size ? Math.max(...sizes.values()) : null;
}

/** Follows the size of an element that draws a picture, until the returned function is called. */
export function followDrawn(element: Element, userId: string, source: Picture): () => void {
  const key: Key = `${source}:${userId}`;
  const measure = () => {
    const { width, height } = element.getBoundingClientRect();
    const size = Math.round(Math.max(width, height) * (window.devicePixelRatio || 1));
    const sizes = drawn.get(key) ?? new Map<Element, number>();
    if (sizes.get(element) === size) {
      return;
    }
    drawn.set(key, sizes.set(element, size));
    changed();
  };
  measure();
  const observer = typeof ResizeObserver === 'undefined' ? null : new ResizeObserver(measure);
  observer?.observe(element);

  return () => {
    observer?.disconnect();
    const sizes = drawn.get(key);
    sizes?.delete(element);
    if (sizes?.size === 0) {
      drawn.delete(key);
    }
    changed();
  };
}
