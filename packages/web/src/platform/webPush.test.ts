import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

const push = vi.hoisted(() => ({ config: vi.fn(), subscribe: vi.fn(), unsubscribe: vi.fn() }));
vi.mock('../api/client', () => ({ api: { push } }));

const KEY = btoa(String.fromCharCode(4, ...Array.from({ length: 64 }, (_, i) => i))).replace(/\+/g, '-').replace(/\//g, '_').replace(/=+$/, '');
const OTHER_KEY = KEY.replace(/^B/, 'C');
const bytes = (key: string) => Uint8Array.from(atob(key.replace(/-/g, '+').replace(/_/g, '/')), (c) => c.charCodeAt(0));

class Subscription {
  options: { applicationServerKey: ArrayBuffer };
  unsubscribe = vi.fn(async () => { browser.subscription = null; return true; });
  constructor(key: Uint8Array) { this.options = { applicationServerKey: key.slice().buffer as ArrayBuffer }; }
  toJSON() { return { endpoint: 'https://push.example/me', keys: { p256dh: 'p', auth: 'a' } }; }
}

let browser: { subscription: Subscription | null; registered: boolean };
let web: typeof import('./webPush');

beforeEach(async () => {
  vi.resetModules();
  localStorage.clear();
  browser = { subscription: null, registered: false };
  const registration = {
    active: {}, scope: 'https://veyvox.example/__push/',
    getNotifications: vi.fn(async () => []),
    unregister: vi.fn(async () => { browser.registered = false; return true; }),
    pushManager: {
      getSubscription: vi.fn(async () => browser.subscription),
      subscribe: vi.fn(async ({ applicationServerKey }: { applicationServerKey: Uint8Array }) => {
        browser.subscription = new Subscription(applicationServerKey);
        return browser.subscription;
      }),
    },
  };
  vi.stubGlobal('isSecureContext', true);
  vi.stubGlobal('Notification', { permission: 'granted' });
  vi.stubGlobal('PushManager', class {});
  Object.defineProperty(navigator, 'serviceWorker', {
    configurable: true,
    value: {
      register: vi.fn(async () => { browser.registered = true; return registration; }),
      getRegistration: vi.fn(async () => (browser.registered ? registration : undefined)),
    },
  });
  push.config.mockReset().mockResolvedValue({ publicKey: KEY });
  push.subscribe.mockReset().mockResolvedValue(undefined);
  push.unsubscribe.mockReset().mockResolvedValue(undefined);
  web = await import('./webPush');
});
afterEach(() => {
  vi.unstubAllGlobals();
  Reflect.deleteProperty(navigator, 'serviceWorker');
});

describe('web push of this browser', () => {
  it('subscribes with the server\'s key and keeps the subscription when repeated', async () => {
    await web.enableWebPush();
    const first = browser.subscription;
    await web.enableWebPush();
    expect(web.getWebPushStatus()).toBe('active');
    expect(browser.subscription).toBe(first);
    expect(push.subscribe).toHaveBeenLastCalledWith({ endpoint: 'https://push.example/me', keys: { p256dh: 'p', auth: 'a' } });
  });

  it('subscribes anew when the server has another key', async () => {
    browser.subscription = new Subscription(bytes(OTHER_KEY));
    const old = browser.subscription;
    await web.enableWebPush();
    expect(old.unsubscribe).toHaveBeenCalled();
    expect(new Uint8Array(browser.subscription!.options.applicationServerKey)).toEqual(bytes(KEY));
  });

  it('says so when the server has push turned off, or it failed', async () => {
    push.config.mockResolvedValue({ publicKey: null });
    await web.enableWebPush();
    expect(web.getWebPushStatus()).toBe('disabled');
    expect(browser).toMatchObject({ subscription: null, registered: true });
    push.config.mockRejectedValue(new Error('offline'));
    await web.enableWebPush();
    expect(web.getWebPushStatus()).toBe('failed');
  });

  it('tells the server at once when it ends, then drops the subscription and the worker', async () => {
    await web.enableWebPush();
    const done = web.disableWebPush();
    // Before anything is awaited: signing out clears the token right after.
    expect(push.unsubscribe).toHaveBeenCalledWith('https://push.example/me');
    await done;
    expect(browser).toEqual({ subscription: null, registered: false });
    expect(web.getWebPushStatus()).toBe('off');
  });

  it('ends although the browser never answered', async () => {
    const { pushManager } = await navigator.serviceWorker.register('/push-sw.js');
    vi.mocked(pushManager.subscribe).mockReturnValue(new Promise(() => {}));
    const starting = web.enableWebPush();
    await vi.waitFor(() => expect(pushManager.subscribe).toHaveBeenCalled());
    await web.disableWebPush();
    await starting;
    expect(browser.registered).toBe(false);
    expect(web.getWebPushStatus()).toBe('off');
  });

  it('leaves nothing behind when it ends while it is starting', async () => {
    const starting = web.enableWebPush();
    await web.disableWebPush();
    await starting;
    expect(browser).toEqual({ subscription: null, registered: false });
    expect(push.subscribe).not.toHaveBeenCalled();
  });
});
