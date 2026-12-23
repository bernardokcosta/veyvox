import { readFileSync } from 'node:fs';
import path from 'node:path';
import { beforeEach, describe, expect, it, vi } from 'vitest';

// public/push-sw.js is plain JavaScript outside the bundle: it runs here in a
// stand-in for its worker scope.
const SOURCE = readFileSync(path.resolve(import.meta.dirname, '../../public/push-sw.js'), 'utf8');

interface Shown { title: string; tag: string; body: string; data: Record<string, unknown>; close: () => void }

function startWorker(words: Record<string, string> | null = null) {
  const handlers = new Map<string, (event: unknown) => void>();
  const shown: Shown[] = [];
  const windows: Array<{ focused: boolean; visibilityState: string; postMessage: ReturnType<typeof vi.fn>; focus: ReturnType<typeof vi.fn> }> = [];
  const openWindow = vi.fn(async () => null);
  const self = {
    addEventListener: (type: string, handler: (event: unknown) => void) => handlers.set(type, handler),
    skipWaiting: vi.fn(),
    setTimeout: (run: () => void) => { run(); },
    caches: { open: async () => ({ match: async () => (words ? { json: async () => words } : undefined) }) },
    clients: { matchAll: async () => windows, openWindow },
    registration: {
      getNotifications: async (filter?: { tag: string }) => shown.filter((n) => !filter || n.tag === filter.tag),
      showNotification: async (title: string, options: Omit<Shown, 'title' | 'close'>) => {
        const old = shown.findIndex((n) => n.tag === options.tag);
        if (old !== -1) shown.splice(old, 1);
        const entry: Shown = { title, ...options, close: () => { shown.splice(shown.indexOf(entry), 1); } };
        shown.push(entry);
      },
    },
  };
  new Function('self', SOURCE)(self);
  const dispatch = async (type: string, event: object) => {
    let work: Promise<unknown> = Promise.resolve();
    handlers.get(type)!({ ...event, waitUntil: (promise: Promise<unknown>) => { work = promise; } });
    await work;
  };
  return {
    shown, windows, openWindow,
    push: (payload: unknown) => dispatch('push', { data: { json: () => payload } }),
    click: (data: object) => dispatch('notificationclick', { notification: { data, close: vi.fn() } }),
  };
}

const message = (extra: object = {}) => ({
  v: 1, kind: 'message', tag: 'msg:chat', id: '100', channelId: 'chat', spaceId: 'space',
  authorName: 'Olle', channelName: 'general', spaceName: 'Garden', text: 'hello', sticker: false, ...extra,
});
let worker: ReturnType<typeof startWorker>;
beforeEach(() => { worker = startWorker(); });

describe('a push', () => {
  it('says who wrote, and where', async () => {
    await worker.push(message());
    expect(worker.shown).toMatchObject([{ title: 'Olle (#general, Garden)', body: 'hello', tag: 'msg:chat' }]);
    await worker.push(message({ tag: 'msg:dm', spaceId: null, channelName: null, spaceName: null, text: null }));
    expect(worker.shown[1]).toMatchObject({ title: 'Olle', body: 'Sent an attachment' });
  });

  it('uses the words the page left', async () => {
    worker = startWorker({ callTitle: 'Eingehender Anruf', missedCallTitle: 'Verpasst' });
    await worker.push({ v: 1, kind: 'missed_call', tag: 'call:dm', channelId: 'dm', callerName: 'Olle' });
    expect(worker.shown).toMatchObject([{ title: 'Verpasst', body: 'Olle' }]);
  });

  it('is silent while the app has the focus, and for what it cannot read', async () => {
    worker.windows.push({ focused: true, visibilityState: 'visible', postMessage: vi.fn(), focus: vi.fn() });
    await worker.push(message());
    worker.windows.length = 0;
    await worker.push({ v: 2, kind: 'message', tag: 'x' });
    await worker.push(null);
    expect(worker.shown).toEqual([]);
  });

  it('does not repeat what the open app showed, but replaces it with something newer', async () => {
    await worker.push(message({ id: '99999' }));
    await worker.push(message({ id: '99999', text: 'again' }));
    await worker.push(message({ id: '99998', text: 'late' }));
    expect(worker.shown).toMatchObject([{ body: 'hello' }]);
    await worker.push(message({ id: '100000', text: 'newer' }));
    expect(worker.shown).toMatchObject([{ body: 'newer' }]);
  });

  it('takes a ring away when it is over', async () => {
    await worker.push({ v: 1, kind: 'incoming_call', tag: 'call:dm', channelId: 'dm', callerName: 'Olle' });
    expect(worker.shown).toEqual([]);
  });
});

describe('a click', () => {
  it('goes to an open window, or opens the conversation', async () => {
    const data = { kind: 'message', channelId: 'chat', spaceId: 'space' };
    await worker.click(data);
    expect(worker.openWindow).toHaveBeenLastCalledWith('/channels/space/chat#notification');
    await worker.click({ kind: 'message', channelId: 'dm' });
    expect(worker.openWindow).toHaveBeenLastCalledWith('/channels/%40me/dm#notification');
    const window = { focused: false, visibilityState: 'hidden', postMessage: vi.fn(), focus: vi.fn(async () => undefined) };
    worker.windows.push(window);
    await worker.click(data);
    expect(window.postMessage).toHaveBeenCalledWith({ type: 'veyvox-notification-click', data });
    expect(window.focus).toHaveBeenCalled();
    expect(worker.openWindow).toHaveBeenCalledTimes(2);
  });
});
