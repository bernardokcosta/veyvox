import { api } from '../api/client';
import { getAndroidHost } from './androidHost';
import { isElectron } from './platform';

/**
 * This browser's notifications (docs/systems/push.md, "Client rules"): the worker
 * that shows them (`public/push-sw.js`) and its Web Push subscription. The
 * desktop and Android apps have their own and use none of this.
 */

const WORKER_URL = '/push-sw.js';
const WORKER_SCOPE = '/__push/';
const STRINGS_CACHE = 'veyvox-notification-strings';
const STRINGS_URL = '/__push/strings.json';
/** The endpoint the server holds for this browser: signing out has no time to ask the browser for it. */
const ENDPOINT_KEY = 'veyvox_push_endpoint';
const ACTIVATION_LIMIT_MS = 15_000;
/** A browser that cannot reach its push service may leave `subscribe` unanswered. */
const SUBSCRIBE_LIMIT_MS = 20_000;

/**
 * - `off`: not subscribed.
 * - `active`: the server pushes to this browser, open or not.
 * - `disabled`: the server's operator turned push off.
 * - `failed`: the browser or its push service refused, or could not be reached.
 */
export type WebPushStatus = 'off' | 'active' | 'disabled' | 'failed';

/** What a notification of the worker carries for its click. */
export interface WorkerNotificationData {
  kind?: string;
  id?: string;
  channelId?: string;
  spaceId?: string;
}

let status: WebPushStatus = 'off';
let registration: ServiceWorkerRegistration | null = null;
const listeners = new Set<() => void>();

function setStatus(next: WebPushStatus): void {
  if (status === next) return;
  status = next;
  for (const listener of listeners) listener();
}

export function getWebPushStatus(): WebPushStatus {
  return status;
}

export function subscribeWebPush(listener: () => void): () => void {
  listeners.add(listener);
  return () => { listeners.delete(listener); };
}

/** Whether this is a browser whose notifications come from the worker. */
export function hasNotificationWorker(): boolean {
  return !isElectron() && !getAndroidHost() && window.isSecureContext
    && 'serviceWorker' in navigator && 'Notification' in window;
}

function rememberEndpoint(endpoint: string | null): void {
  try {
    if (endpoint) localStorage.setItem(ENDPOINT_KEY, endpoint);
    else localStorage.removeItem(ENDPOINT_KEY);
  } catch {
    // Storage is unavailable: the subscription itself is still dropped on sign-out.
  }
}

function rememberedEndpoint(): string | null {
  try {
    return localStorage.getItem(ENDPOINT_KEY);
  } catch {
    return null;
  }
}

function keyBytes(value: string): Uint8Array<ArrayBuffer> {
  const binary = atob(value.replace(/-/g, '+').replace(/_/g, '/'));
  const bytes = new Uint8Array(new ArrayBuffer(binary.length));
  for (let i = 0; i < binary.length; i++) bytes[i] = binary.charCodeAt(i);
  return bytes;
}

function madeWith(subscription: PushSubscription, key: Uint8Array): boolean {
  const current = subscription.options.applicationServerKey;
  if (!current) return false;
  const bytes = new Uint8Array(current);
  return bytes.length === key.length && bytes.every((byte, i) => byte === key[i]);
}

async function findRegistration(): Promise<ServiceWorkerRegistration | null> {
  if (registration) return registration;
  // Asks for the most specific scope, which may be the app's own worker.
  const found = await navigator.serviceWorker.getRegistration(WORKER_SCOPE);
  return found && new URL(found.scope).pathname === WORKER_SCOPE ? found : null;
}

function activated(target: ServiceWorkerRegistration): Promise<void> {
  if (target.active) return Promise.resolve();
  const worker = target.installing ?? target.waiting;
  return new Promise((resolve, reject) => {
    const timer = setTimeout(() => reject(new Error('The notification worker did not start')), ACTIVATION_LIMIT_MS);
    const check = () => {
      if (worker?.state === 'activated') resolve();
      else if (!worker || worker.state === 'redundant') reject(new Error('The notification worker was refused'));
      else return;
      clearTimeout(timer);
    };
    worker?.addEventListener('statechange', check);
    check();
  });
}

// One change at a time: a sign-out and the next sign-in can follow each other closely.
let queue: Promise<unknown> = Promise.resolve();
/** Counts what was asked for; an attempt a later request overtook gives up. */
let request = 0;
/** Ends the wait of the attempt under way. */
let giveUp: (() => void) | null = null;

function overtake(): number {
  request += 1;
  giveUp?.();
  return request;
}

/** `pending`, unless it takes too long or a later request overtakes it. */
function whileWanted<T>(pending: Promise<T>): Promise<T> {
  return new Promise((resolve, reject) => {
    const stop = () => reject(new Error('The browser did not subscribe'));
    const timer = setTimeout(stop, SUBSCRIBE_LIMIT_MS);
    giveUp = stop;
    void pending.then(resolve, reject).finally(() => {
      clearTimeout(timer);
      if (giveUp === stop) giveUp = null;
    });
  });
}

function enqueue(task: () => Promise<void>): Promise<void> {
  const run = queue.then(task, task);
  queue = run.catch(() => undefined);
  return run;
}

/**
 * Start the worker and subscribe this browser for the signed-in account. Safe
 * to repeat: the subscription is kept, and bound to the current session. The
 * caller has the notification permission already.
 */
export function enableWebPush(): Promise<void> {
  const mine = overtake();
  const overtaken = () => mine !== request;
  return enqueue(async () => {
    if (overtaken() || !hasNotificationWorker()) return;
    try {
      const target = await navigator.serviceWorker.register(WORKER_URL, { scope: WORKER_SCOPE });
      await activated(target);
      registration = target;
      if (!('PushManager' in window)) { setStatus('failed'); return; }
      const { publicKey } = await api.push.config();
      if (overtaken()) return;
      let subscription = await target.pushManager.getSubscription();
      const key = publicKey === null ? null : keyBytes(publicKey);
      if (subscription && (!key || !madeWith(subscription, key))) {
        // Push is off, or the server has another key: nothing can arrive here any more.
        await subscription.unsubscribe();
        subscription = null;
      }
      if (!key) { rememberEndpoint(null); setStatus('disabled'); return; }
      subscription ??= await whileWanted(target.pushManager.subscribe({ userVisibleOnly: true, applicationServerKey: key }));
      if (overtaken()) return;
      const { endpoint, keys } = subscription.toJSON();
      if (!endpoint || !keys?.p256dh || !keys.auth) throw new Error('The subscription is incomplete');
      // Before the request: a sign-out while it runs has to name it.
      rememberEndpoint(endpoint);
      await api.push.subscribe({ endpoint, keys: { p256dh: keys.p256dh, auth: keys.auth } });
      if (!overtaken()) setStatus('active');
    } catch {
      // Notifications still work while the app is open; the panel says so.
      if (!overtaken()) setStatus('failed');
    }
  });
}

/**
 * End this browser's notifications: turned off, or signed out. The server is
 * told at once, while the session can still authenticate it. The subscription
 * is dropped as well, so a server that missed it learns from the push service.
 */
export function disableWebPush(): Promise<void> {
  overtake();
  const endpoint = rememberedEndpoint();
  rememberEndpoint(null);
  if (endpoint) void api.push.unsubscribe(endpoint).catch(() => undefined);
  setStatus('off');
  return enqueue(async () => {
    if (!hasNotificationWorker()) return;
    const target = await findRegistration();
    registration = null;
    if (!target) return;
    for (const notification of await target.getNotifications()) notification.close();
    await (await target.pushManager?.getSubscription())?.unsubscribe();
    await target.unregister();
  }).catch(() => undefined);
}

/**
 * Show a notification of the open app through the worker, so a push for the
 * same thing finds it (`isShown` in push-sw.js). False when there is none.
 */
export function showThroughWorker(title: string, options: NotificationOptions & { data: WorkerNotificationData }): boolean {
  if (!registration) return false;
  void registration.showNotification(title, options).catch(() => undefined);
  return true;
}

/** Close shown notifications whose place the user has since seen. */
export async function closeWorkerNotifications(seen: (data: WorkerNotificationData) => boolean): Promise<void> {
  if (!registration) return;
  try {
    for (const notification of await registration.getNotifications()) {
      if (seen((notification.data ?? {}) as WorkerNotificationData)) notification.close();
    }
  } catch {
    // Nothing to close.
  }
}

/** A click on a notification of the worker, while the app is open. */
export function onWorkerNotificationClick(callback: (data: WorkerNotificationData) => void): () => void {
  if (!hasNotificationWorker()) return () => {};
  const listener = ({ data }: MessageEvent<{ type?: unknown; data?: WorkerNotificationData } | null>) => {
    if (data?.type === 'veyvox-notification-click') callback(data.data ?? {});
  };
  navigator.serviceWorker.addEventListener('message', listener);
  return () => navigator.serviceWorker.removeEventListener('message', listener);
}

/** Leave the worker its words, in the language chosen here. */
export async function storeWorkerStrings(strings: Record<string, string>): Promise<void> {
  if (!('caches' in window)) return;
  try {
    const cache = await caches.open(STRINGS_CACHE);
    await cache.put(STRINGS_URL, new Response(JSON.stringify(strings), { headers: { 'Content-Type': 'application/json' } }));
  } catch {
    // The worker falls back to English.
  }
}
