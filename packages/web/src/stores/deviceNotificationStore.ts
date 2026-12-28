import { create } from 'zustand';
import { getAndroidHost } from '../platform/androidHost';
import { isElectron } from '../platform/platform';

/**
 * Whether this device shows notifications (push.md, "Client rules"). Kept on the
 * device: the same account may want them on a phone and not on a shared
 * computer. A browser starts with them off, and is asked for its permission
 * only by the switch. The desktop app starts with them on; Android decides in
 * its own settings.
 */
const STORAGE_KEY = 'veyvox_notifications';

export type BrowserPermission = NotificationPermission | 'unsupported';

function readPermission(): BrowserPermission {
  if (isElectron()) return 'granted';
  if (!('Notification' in window) || !window.isSecureContext) return 'unsupported';
  return Notification.permission;
}

function readChoice(): boolean {
  try {
    const stored = localStorage.getItem(STORAGE_KEY);
    if (stored !== null) return stored === '1';
  } catch {
    // Storage is unavailable: the default.
  }
  return isElectron();
}

interface DeviceNotificationState {
  /** What the user chose here. Notifications also need the permission. */
  chosen: boolean;
  permission: BrowserPermission;
  /** Turning them on in a browser asks for its permission, so call it from the click. */
  setChosen: (on: boolean) => Promise<void>;
  /** It can change at any time in the browser's own settings. */
  refreshPermission: () => void;
}

export const useDeviceNotificationStore = create<DeviceNotificationState>((set) => ({
  chosen: readChoice(),
  permission: readPermission(),
  setChosen: async (on) => {
    let permission = readPermission();
    if (on && permission === 'default') permission = await Notification.requestPermission();
    const chosen = on && permission === 'granted';
    try {
      localStorage.setItem(STORAGE_KEY, chosen ? '1' : '0');
    } catch {
      // The choice lasts until the page reloads.
    }
    set({ chosen, permission });
  },
  refreshPermission: () => set({ permission: readPermission() }),
}));

export const selectDeviceNotificationsOn = (state: DeviceNotificationState): boolean =>
  state.chosen && state.permission === 'granted';

/** Whether an alert may be shown on this device now. */
export function deviceNotificationsOn(): boolean {
  return getAndroidHost() !== null || selectDeviceNotificationsOn(useDeviceNotificationStore.getState());
}
