import type { CallMedia } from './callMedia';

/**
 * The media of the call this client is in, for everything that acts on it from outside.
 * Null outside a call. A client is in one call at a time.
 */
let current: CallMedia | null = null;
const listeners = new Set<() => void>();

export function getCallMedia(): CallMedia | null {
  return current;
}

export function setCallMedia(media: CallMedia | null): void {
  current = media;
  for (const listener of [...listeners]) {
    listener();
  }
}

/** For `useSyncExternalStore`. */
export function subscribeCallMedia(listener: () => void): () => void {
  listeners.add(listener);
  return () => listeners.delete(listener);
}
