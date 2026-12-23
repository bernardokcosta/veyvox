import { useState, useSyncExternalStore } from 'react';
import { useTranslation } from 'react-i18next';
import { getAndroidPermissions, requestAndroidPermission, subscribeAndroidHost } from '../platform/androidHost';
import { useAuthStore } from '../stores/authStore';
import { useSpaceStore } from '../stores/spaceStore';
import { hasVoiceSession, useVoiceStore } from '../stores/voiceStore';
import { ConfirmDialog } from './ui/ConfirmDialog';

const ASKED_KEY = 'veyvox_android_notifications_asked';

function wasAsked(): boolean {
  try {
    return localStorage.getItem(ASKED_KEY) === '1';
  } catch {
    return false;
  }
}

/**
 * Offers notifications once per device, after signing in and never over a
 * call: Android shows its own dialog only a few times, so it is spent on
 * someone who has just read what it is for. Later changes are made in
 * Settings, Android.
 */
export function AndroidNotificationPrompt() {
  const { t } = useTranslation('mobile');
  const permissions = useSyncExternalStore(subscribeAndroidHost, getAndroidPermissions);
  const loaded = useSpaceStore((s) => s.spaces.length > 0 || s.dmChannels.length > 0);
  const signedIn = useAuthStore((s) => s.user !== null);
  const inCall = useVoiceStore(hasVoiceSession);
  const [asked, setAsked] = useState(wasAsked);

  const answer = (enable: boolean) => {
    setAsked(true);
    try {
      localStorage.setItem(ASKED_KEY, '1');
    } catch {
      // Storage is unavailable: it is not offered again until the page reloads.
    }
    if (enable) requestAndroidPermission('notifications');
  };

  return (
    <ConfirmDialog
      isOpen={!asked && permissions?.notifications === 'prompt' && signedIn && loaded && !inCall}
      onClose={() => answer(false)}
      onConfirm={() => answer(true)}
      variant="primary"
      title={t('android.notifications')}
      description={t('android.notificationsHint')}
      confirmLabel={t('android.enable')}
      cancelLabel={t('android.later')}
    />
  );
}
