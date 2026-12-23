import { isElectron, getElectronAPI } from './platform';
import { getAndroidHost, onAndroidOpen, showAndroidAlert, type AndroidAlertKind } from './androidHost';

export interface NotificationOptions {
  channelId?: string;
  spaceId?: string;
  userId?: string;
  /** What raised it: the Android app files each kind under its own category. */
  kind?: AndroidAlertKind;
}

const clicks = new EventTarget();

/** One subscription per mounted controller, including older desktop bridges. */
export function onNotificationClick(callback: (options: NotificationOptions) => void): () => void {
  const handler = (event: Event) => callback((event as CustomEvent<NotificationOptions>).detail);
  clicks.addEventListener('click', handler);
  const unsubscribe = getElectronAPI()?.onNotificationClick?.(callback);
  const stopAndroid = onAndroidOpen(callback);
  return () => {
    stopAndroid();
    clicks.removeEventListener('click', handler);
    unsubscribe?.();
  };
}

export function sendNotification(title: string, body: string, options?: NotificationOptions): void {
  if (isElectron()) {
    getElectronAPI()!.showNotification(title, body, options);
  } else if (getAndroidHost()) {
    // Android WebView has no Notification API of its own.
    const { kind = 'channel', ...target } = options ?? {};
    showAndroidAlert({ kind, title, body, ...target });
  } else if ('Notification' in window && Notification.permission === 'granted') {
    const notification = new Notification(title, { body, icon: '/icons/icon-192.png' });
    notification.onclick = () => {
      window.focus();
      notification.close();
      if (options) clicks.dispatchEvent(new CustomEvent('click', { detail: options }));
    };
  }
}

export function requestNotificationPermission(): Promise<boolean> {
  if (isElectron()) return Promise.resolve(true);
  if (!('Notification' in window)) return Promise.resolve(false);
  return Notification.requestPermission().then((p) => p === 'granted');
}

export function updateBadgeCount(count: number): void {
  if (isElectron()) {
    getElectronAPI()!.setBadgeCount(count);
  }
}
