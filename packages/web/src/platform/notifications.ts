import { isElectron, getElectronAPI } from './platform';
import { onWorkerNotificationClick, showThroughWorker } from './webPush';
import { getAndroidHost, onAndroidOpen, showAndroidAlert, type AndroidAlertKind } from './androidHost';

export interface AlertOptions {
  /** The message, so a push for the same one is not shown again. */
  messageId?: string;
  channelId?: string;
  spaceId?: string;
  userId?: string;
  /** What raised it: the Android app files each kind under its own category. */
  kind?: AndroidAlertKind | 'friend_request';
  /** Raised in this browser for whoever is signed in here: signing out closes it. */
  own?: boolean;
}

const clicks = new EventTarget();

/** One subscription per mounted controller, including older desktop bridges. */
export function onNotificationClick(callback: (options: AlertOptions) => void): () => void {
  const handler = (event: Event) => callback((event as CustomEvent<AlertOptions>).detail);
  clicks.addEventListener('click', handler);
  const unsubscribe = getElectronAPI()?.onNotificationClick?.(callback);
  const stopAndroid = onAndroidOpen(callback);
  const stopWorker = onWorkerNotificationClick(({ kind, channelId, spaceId }) => callback({
    channelId, spaceId, own: true, ...(kind === 'friend_request' ? { kind } : {}),
  }));
  return () => {
    stopAndroid();
    stopWorker();
    clicks.removeEventListener('click', handler);
    unsubscribe?.();
  };
}

/** The `kind` and `tag` a push for the same thing has (docs/systems/push.md, "Twice the same"). */
function workerIdentity({ kind, messageId, channelId, userId }: AlertOptions): { kind: string; tag: string } {
  if (kind === 'incoming_call') return { kind, tag: `call:${channelId}` };
  if (kind === 'friend_request') return { kind, tag: `friend:${userId}` };
  return { kind: 'message', tag: `msg:${channelId ?? messageId}` };
}

function showInBrowser(title: string, body: string, options: AlertOptions = {}): void {
  const { kind, tag } = workerIdentity(options);
  const shared = { body, tag, icon: '/icons/icon-192.png', requireInteraction: kind === 'incoming_call' };
  // `renotify` is missing from TypeScript's DOM types, which only list what every browser has.
  const alerting = { ...shared, renotify: true };
  if (showThroughWorker(title, { ...alerting, data: { kind, id: options.messageId, channelId: options.channelId, spaceId: options.spaceId } })) return;
  let notification: Notification;
  try {
    notification = new Notification(title, alerting);
  } catch {
    // Chrome on Android only shows notifications of a worker, which is still starting.
    return;
  }
  notification.onclick = () => {
    window.focus();
    notification.close();
    clicks.dispatchEvent(new CustomEvent('click', { detail: options }));
  };
}

export function sendNotification(title: string, body: string, options?: AlertOptions): void {
  if (isElectron()) {
    getElectronAPI()!.showNotification(title, body, options);
  } else if (getAndroidHost()) {
    // Android WebView has no Notification API of its own.
    const { kind = 'channel', channelId, spaceId, userId } = options ?? {};
    showAndroidAlert({ kind: kind === 'friend_request' ? 'dm' : kind, title, body, channelId, spaceId, userId });
  } else if ('Notification' in window && Notification.permission === 'granted') {
    showInBrowser(title, body, options);
  }
}

export function updateBadgeCount(count: number): void {
  if (isElectron()) {
    getElectronAPI()!.setBadgeCount(count);
  } else if ('setAppBadge' in navigator) {
    // Only an installed app has an icon to draw on; elsewhere this does nothing.
    void (count > 0 ? navigator.setAppBadge(count) : navigator.clearAppBadge()).catch(() => undefined);
  }
}
