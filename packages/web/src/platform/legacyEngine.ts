/**
 * What the client needs from an engine and Android 10's first System WebView
 * (Chromium 74) does not have. A phone whose WebView never updated, or a fresh
 * emulator, otherwise shows a black screen. The build lowers the syntax and
 * most CSS (`build.target` in vite.config.ts); this covers the rest, and does
 * nothing on a current engine. Import it before anything else.
 *
 * Only what the client and its dependencies call belongs here.
 */

function define(target: object, name: string, value: unknown): void {
  if (name in target) return;
  Object.defineProperty(target, name, { value, configurable: true, writable: true });
}

function at(this: ArrayLike<unknown>, index: number): unknown {
  const start = Math.trunc(index) || 0;
  return this[start < 0 ? this.length + start : start];
}

function replaceAll(this: string, search: string | RegExp, replacement: string | ((match: string) => string)): string {
  const pattern = typeof search === 'string'
    ? new RegExp(search.replace(/[.*+?^${}()|[\]\\]/g, '\\$&'), 'g')
    : search;
  return typeof replacement === 'string' ? this.replace(pattern, replacement) : this.replace(pattern, replacement);
}

/** Plain data only, which is all the client clones: objects, arrays, maps, sets and dates. */
export function clonePlainData(value: unknown, seen: Map<object, unknown> = new Map()): unknown {
  if (typeof value === 'function' || typeof value === 'symbol') {
    throw new DOMException('The value could not be cloned', 'DataCloneError');
  }
  if (typeof value !== 'object' || value === null) return value;
  const known = seen.get(value);
  if (known !== undefined) return known;
  if (value instanceof Date) return new Date(value.getTime());
  if (value instanceof ArrayBuffer) return value.slice(0);
  if (Array.isArray(value)) {
    const copy: unknown[] = [];
    seen.set(value, copy);
    for (const item of value) copy.push(clonePlainData(item, seen));
    return copy;
  }
  if (value instanceof Map) {
    const copy = new Map<unknown, unknown>();
    seen.set(value, copy);
    for (const [key, item] of value) copy.set(clonePlainData(key, seen), clonePlainData(item, seen));
    return copy;
  }
  if (value instanceof Set) {
    const copy = new Set<unknown>();
    seen.set(value, copy);
    for (const item of value) copy.add(clonePlainData(item, seen));
    return copy;
  }
  const copy: Record<string, unknown> = {};
  seen.set(value, copy);
  for (const [key, item] of Object.entries(value)) copy[key] = clonePlainData(item, seen);
  return copy;
}

function allSettled(values: Iterable<unknown>): Promise<PromiseSettledResult<unknown>[]> {
  return Promise.all(Array.from(values, (value) => Promise.resolve(value).then(
    (settled): PromiseSettledResult<unknown> => ({ status: 'fulfilled', value: settled }),
    (reason: unknown): PromiseSettledResult<unknown> => ({ status: 'rejected', reason }),
  )));
}

function randomUUID(): string {
  const bytes = crypto.getRandomValues(new Uint8Array(16));
  bytes[6] = (bytes[6]! & 0x0f) | 0x40;
  bytes[8] = (bytes[8]! & 0x3f) | 0x80;
  const hex = Array.from(bytes, (byte) => byte.toString(16).padStart(2, '0')).join('');
  return [hex.slice(0, 8), hex.slice(8, 12), hex.slice(12, 16), hex.slice(16, 20), hex.slice(20)].join('-');
}

/** Holds its target for good: a small leak instead of a crash. */
class StrongRef<T extends object> {
  constructor(private readonly target: T) {}
  deref(): T { return this.target; }
}

function readBlob(blob: Blob, as: 'readAsArrayBuffer' | 'readAsText'): Promise<string | ArrayBuffer | null> {
  return new Promise((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => resolve(reader.result);
    reader.onerror = () => reject(reader.error ?? new DOMException('The file could not be read', 'NotReadableError'));
    reader[as](blob);
  });
}

function replaceChildren(this: ParentNode & Node, ...nodes: (Node | string)[]): void {
  while (this.lastChild) this.removeChild(this.lastChild);
  this.append(...nodes);
}

export function installMissingApis(): void {
  const typedArray: object = Object.getPrototypeOf(Uint8Array.prototype) as object;
  for (const prototype of [Array.prototype, String.prototype, typedArray]) define(prototype, 'at', at);
  define(String.prototype, 'replaceAll', replaceAll);
  define(Object, 'hasOwn', (target: object, key: PropertyKey) => Object.prototype.hasOwnProperty.call(target, key));
  define(Promise, 'allSettled', allSettled);
  define(globalThis, 'structuredClone', (value: unknown) => clonePlainData(value));
  define(globalThis, 'WeakRef', StrongRef);
  // Only a secure context has it, and a server on plain HTTP is not one.
  if (typeof crypto !== 'undefined') define(crypto, 'randomUUID', randomUUID);
  if (typeof Blob !== 'undefined') {
    define(Blob.prototype, 'arrayBuffer', function arrayBuffer(this: Blob) { return readBlob(this, 'readAsArrayBuffer'); });
    define(Blob.prototype, 'text', function text(this: Blob) { return readBlob(this, 'readAsText'); });
  }
  if (typeof Element !== 'undefined') define(Element.prototype, 'replaceChildren', replaceChildren);
}

/**
 * `gap` in a flex container cannot be tested with `@supports`: it is valid CSS
 * for grid everywhere. Measure it, and let the fallbacks in tailwind.config.js
 * match `html[data-flex-gap="off"]`.
 */
export function markMissingFlexGap(root: HTMLElement = document.documentElement): void {
  const probe = document.createElement('div');
  probe.style.cssText = 'position:absolute;visibility:hidden;display:flex;flex-direction:column;row-gap:1px';
  probe.append(document.createElement('div'), document.createElement('div'));
  root.append(probe);
  const height = probe.scrollHeight;
  probe.remove();
  if (height === 0) root.dataset.flexGap = 'off';
}

installMissingApis();
// aspect-ratio (88) came after flex gap (84): an engine with it needs no measuring.
if (typeof document !== 'undefined' && typeof CSS !== 'undefined' && !CSS.supports('aspect-ratio: 1')) markMissingFlexGap();
