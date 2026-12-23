import { afterEach, describe, expect, it, vi } from 'vitest';
import { clonePlainData, installMissingApis, markMissingFlexGap } from './legacyEngine';

/** Run `body` on an engine without `name`, then put the real one back. */
async function without(target: object, name: string, body: () => void | Promise<void>): Promise<void> {
  const original = Object.getOwnPropertyDescriptor(target, name);
  if (original) Reflect.deleteProperty(target, name);
  try {
    installMissingApis();
    expect(name in target).toBe(true);
    await body();
  } finally {
    if (original) Object.defineProperty(target, name, original);
    else Reflect.deleteProperty(target, name);
  }
}

afterEach(() => {
  delete document.documentElement.dataset.flexGap;
  vi.restoreAllMocks();
});

describe('APIs missing from an Android 10 WebView', () => {
  it('leaves a current engine alone', () => {
    const { at } = Array.prototype;
    const { allSettled } = Promise;
    installMissingApis();
    expect(Array.prototype.at).toBe(at);
    expect(Promise.allSettled).toBe(allSettled);
  });

  it('reads from the end with at()', async () => {
    await without(Array.prototype, 'at', () => {
      expect([1, 2, 3].at(-1)).toBe(3);
      expect([1, 2, 3].at(0)).toBe(1);
      expect([1].at(5)).toBeUndefined();
    });
  });

  it('replaces every literal match, special characters included', async () => {
    await without(String.prototype, 'replaceAll', () => {
      expect('a.b.c'.replaceAll('.', '-')).toBe('a-b-c');
      expect('aXbX'.replaceAll(/X/g, (match) => match.toLowerCase())).toBe('axbx');
    });
  });

  it('settles a mix of results', async () => {
    await without(Promise, 'allSettled', async () => {
      expect(await Promise.allSettled([1, Promise.reject(new Error('no'))])).toEqual([
        { status: 'fulfilled', value: 1 },
        { status: 'rejected', reason: new Error('no') },
      ]);
    });
  });

  it('swaps children', async () => {
    await without(Element.prototype, 'replaceChildren', () => {
      const box = document.createElement('div');
      box.innerHTML = '<i></i><b></b>';
      box.replaceChildren('text');
      expect(box.innerHTML).toBe('text');
    });
  });

  it('makes version 4 ids where the page is not secure', () => {
    vi.stubGlobal('crypto', { getRandomValues: (bytes: Uint8Array) => bytes.fill(0xff) });
    installMissingApis();
    expect(crypto.randomUUID()).toBe('ffffffff-ffff-4fff-bfff-ffffffffffff');
    vi.unstubAllGlobals();
  });
});

describe('clonePlainData', () => {
  it('copies nested data, collections, dates and cycles', () => {
    const source: Record<string, unknown> = { list: [{ a: 1 }], map: new Map([['k', new Set([1])]]), at: new Date(5) };
    source.self = source;
    const copy = clonePlainData(source) as typeof source;
    expect(copy).not.toBe(source);
    expect(copy.list).toEqual([{ a: 1 }]);
    expect(copy.list).not.toBe(source.list);
    expect(copy.map).toEqual(source.map);
    expect(copy.at).toEqual(new Date(5));
    expect(copy.self).toBe(copy);
  });

  it('refuses a function, as the engine does', () => {
    expect(() => clonePlainData({ run: () => {} })).toThrow('could not be cloned');
  });
});

describe('markMissingFlexGap', () => {
  it.each([[0, 'off'], [1, undefined]])('marks the document by the measured gap of %i px', (height, expected) => {
    vi.spyOn(Element.prototype, 'scrollHeight', 'get').mockReturnValue(height);
    markMissingFlexGap();
    expect(document.documentElement.dataset.flexGap).toBe(expected);
    expect(document.documentElement.querySelector(':scope > div')).toBeNull();
  });
});
