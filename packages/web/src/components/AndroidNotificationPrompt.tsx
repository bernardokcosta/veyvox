import { useEffect, useRef, useSyncExternalStore } from 'react';
import { getAndroidPermissions, requestAndroidPermission, subscribeAndroidHost } from '../platform/androidHost';
import { useAuthStore } from '../stores/authStore';
import { useSpaceStore } from '../stores/spaceStore';
import { hasVoiceSession, useVoiceStore } from '../stores/voiceStore';

const ASKED_KEY = 'veyvox_android_notifications_asked';

function wasAsked(): boolean {
  try {
    return localStorage.getItem(ASKED_KEY) === '1';
  } catch {
    return false;
  }
}

/**
 * Asks for notifications once per device, after signing in and never over a
 * call. Android's own dialog is the only question: one from the app before it
 * would ask for the same thing twice. Later changes are made in Settings,
 * Android.
 */
export function AndroidNotificationPrompt() {
  const permissions = useSyncExternalStore(subscribeAndroidHost, getAndroidPermissions);
  const loaded = useSpaceStore((s) => s.spaces.length > 0 || s.dmChannels.length > 0);
  const signedIn = useAuthStore((s) => s.user !== null);
  const inCall = useVoiceStore(hasVoiceSession);
  const asked = useRef(false);
  const due = permissions?.notifications === 'prompt' && signedIn && loaded && !inCall;

  useEffect(() => {
    if (!due || asked.current || wasAsked()) return;
    asked.current = true;
    try {
      localStorage.setItem(ASKED_KEY, '1');
    } catch {
      // Storage is unavailable: it is not asked again until the page reloads.
    }
    requestAndroidPermission('notifications');
  }, [due]);

  return null;
}
