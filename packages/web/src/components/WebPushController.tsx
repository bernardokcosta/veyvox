import { useEffect } from 'react';
import { useTranslation } from 'react-i18next';
import { useAlertCleanup, type AlertCleaner } from '../hooks/useAlertCleanup';
import { closeWorkerNotifications, disableWebPush, enableWebPush, getWebPushStatus, hasNotificationWorker, storeWorkerStrings } from '../platform/webPush';
import { useAuthStore } from '../stores/authStore';
import { selectDeviceNotificationsOn, useDeviceNotificationStore } from '../stores/deviceNotificationStore';

/**
 * Headless: keeps this browser subscribed to Web Push while its notifications
 * are on, under the current session, and ends that when they are turned off
 * (docs/systems/push.md, "Client rules"). It never asks for the permission. Signing
 * out unsubscribes in `authStore.logout`.
 */
export function WebPushController() {
  return hasNotificationWorker() ? <BrowserNotifications /> : null;
}

const CLEANER: AlertCleaner = {
  clearMessages: (seen) => { void closeWorkerNotifications((data) => data.kind === 'message' && !!data.channelId && seen(data.channelId)); },
  clearRing: () => { void closeWorkerNotifications((data) => data.kind === 'incoming_call'); },
  clearAll: () => { void closeWorkerNotifications(() => true); },
};

function BrowserNotifications() {
  const { t, i18n: { language } } = useTranslation(['chat', 'voice', 'social']);
  const on = useDeviceNotificationStore(selectDeviceNotificationsOn);
  const refreshPermission = useDeviceNotificationStore((s) => s.refreshPermission);
  const userId = useAuthStore((s) => s.user?.id);
  // A new password starts a new session, which has to register again.
  const token = useAuthStore((s) => s.token);
  useAlertCleanup(CLEANER);

  useEffect(() => {
    const onFocus = () => {
      refreshPermission();
      // Such as a start without a network.
      if (getWebPushStatus() === 'failed') void enableWebPush();
    };
    window.addEventListener('focus', onFocus);
    return () => window.removeEventListener('focus', onFocus);
  }, [refreshPermission]);

  useEffect(() => {
    if (!on) return;
    // With the worker's own placeholders left in (push-sw.js).
    void storeWorkerStrings({
      attachmentOnly: t('chat:notification.attachmentOnly'),
      sticker: t('chat:stickers.sticker'),
      callTitle: t('voice:incomingCall.notificationTitle'),
      callBody: t('voice:incomingCall.notificationBody', { name: '{{name}}' }),
      missedCallTitle: t('voice:history.status.missed'),
      friendTitle: t('social:notification.requestTitle'),
      friendBody: t('social:notification.requestBody', { name: '{{name}}' }),
    });
  }, [on, t, language]);

  useEffect(() => {
    if (!userId || !token) return;
    // Also when the permission was withdrawn in the browser's settings.
    void (on ? enableWebPush() : disableWebPush());
  }, [on, userId, token]);

  return null;
}
