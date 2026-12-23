import { useSyncExternalStore } from 'react';

// One timer for every subscriber, armed only while there is one.
const listeners = new Set<() => void>();
let timer: ReturnType<typeof setTimeout> | undefined;

function today(): string {
  return new Date().toDateString();
}

function arm(): void {
  const now = new Date();
  const midnight = new Date(now.getFullYear(), now.getMonth(), now.getDate() + 1);
  timer = setTimeout(() => {
    arm();
    for (const listener of [...listeners]) listener();
  }, midnight.getTime() - now.getTime() + 1);
}

function subscribe(listener: () => void): () => void {
  listeners.add(listener);
  if (timer === undefined) arm();
  return () => {
    listeners.delete(listener);
    if (listeners.size > 0) return;
    clearTimeout(timer);
    timer = undefined;
  };
}

/**
 * The current day, re-rendering the caller when it changes. For labels that
 * name a day relative to now ("Today at…"), in components nothing else
 * re-renders.
 */
export function useToday(): string {
  return useSyncExternalStore(subscribe, today, today);
}
