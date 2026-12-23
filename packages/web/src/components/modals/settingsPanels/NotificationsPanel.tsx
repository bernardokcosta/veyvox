import { useState, useSyncExternalStore } from 'react';
import { useTranslation } from 'react-i18next';
import { sendNotification } from '../../../platform/notifications';
import { isElectron } from '../../../platform/platform';
import { getWebPushStatus, subscribeWebPush } from '../../../platform/webPush';
import { selectDeviceNotificationsOn, useDeviceNotificationStore } from '../../../stores/deviceNotificationStore';
import { Toggle } from '../../ui/Toggle';
import { SectionShell } from './_shared/SettingsPickerPrimitives';

/** Apple gives notifications only to a web app opened from the Home Screen. */
function needsHomeScreen(): boolean {
  const { userAgent, platform, maxTouchPoints } = navigator;
  const appleTouch = /iPhone|iPad|iPod/.test(userAgent) || (platform === 'MacIntel' && maxTouchPoints > 1);
  return appleTouch && !window.matchMedia?.('(display-mode: standalone)').matches;
}

/**
 * Whether this device shows notifications (docs/systems/push.md). What alerts
 * is decided per space and channel. The Android app has these in its own page.
 */
export function NotificationsPanel() {
  const { t } = useTranslation(['settings', 'mobile']);
  const permission = useDeviceNotificationStore((s) => s.permission);
  const on = useDeviceNotificationStore(selectDeviceNotificationsOn);
  const setChosen = useDeviceNotificationStore((s) => s.setChosen);
  const push = useSyncExternalStore(subscribeWebPush, getWebPushStatus);
  const [busy, setBusy] = useState(false);
  const desktop = isElectron();

  const change = async (next: boolean) => {
    setBusy(true);
    try {
      await setChosen(next);
    } finally {
      setBusy(false);
    }
  };

  const problem = permission === 'unsupported'
    ? needsHomeScreen() ? t('settings:notifications.homeScreen')
      : window.isSecureContext ? t('settings:notifications.unsupported') : t('settings:notifications.needsHttps')
    : permission === 'denied' ? t('settings:notifications.blocked') : null;
  const reach = desktop || !on ? null
    : push === 'active' ? t('settings:notifications.active')
      : push === 'disabled' ? t('settings:notifications.disabled')
        : push === 'failed' ? t('settings:notifications.failed') : null;

  return (
    <SectionShell title={t('settings:nav.tabs.notifications')}>
      <div className="flex items-center gap-4">
        <div className="flex-1 min-w-0">
          <div className="text-sm text-txt-primary">{t('settings:notifications.label')}</div>
          <div className="text-xs text-txt-tertiary mt-0.5">{t('settings:notifications.hint')}</div>
        </div>
        <Toggle
          enabled={on}
          onChange={(next) => { void change(next); }}
          disabled={busy || problem !== null}
          ariaLabel={t('settings:notifications.label')}
        />
      </div>
      {(problem ?? reach) && (
        <p role="status" className={`text-xs mt-3 ${problem || push !== 'active' ? 'text-accent-amber' : 'text-txt-secondary'}`}>{problem ?? reach}</p>
      )}
      {!desktop && !problem && <p className="text-xs text-txt-tertiary mt-3">{t('settings:notifications.privacy')}</p>}
      {on && (
        <button
          type="button"
          className="mt-3 px-3 py-1.5 touch:min-h-10 text-xs font-medium rounded-lg bg-interactive-hover hover:bg-interactive-selected text-txt-primary transition-colors"
          onClick={() => sendNotification('Veyvox', t('mobile:android.testBody'), { messageId: 'test', own: true })}
        >
          {t('mobile:android.test')}
        </button>
      )}
    </SectionShell>
  );
}
