import { useSyncExternalStore, type ReactNode } from 'react';
import { useTranslation } from 'react-i18next';
import {
  getAndroidPermissions,
  openAndroidSettings,
  requestAndroidPermission,
  showAndroidAlert,
  subscribeAndroidHost,
  type AndroidPermissionState,
} from '../../../platform/androidHost';
import { SectionShell } from './_shared/SettingsPickerPrimitives';

const BUTTON = 'px-3 py-1.5 touch:min-h-10 text-xs font-medium rounded-lg bg-interactive-hover hover:bg-interactive-selected text-txt-primary transition-colors shrink-0';

function PermissionRow({ label, hint, state, children }: {
  label: string; hint: string; state: AndroidPermissionState; children?: ReactNode;
}) {
  const { t } = useTranslation(['mobile', 'common']);
  return (
    <div className="flex items-center gap-3 py-2">
      <div className="flex-1 min-w-0">
        <div className="text-sm text-txt-primary">{label}</div>
        <div className="text-xs text-txt-tertiary mt-0.5">{hint}</div>
        <div className={`text-xs mt-1 ${state === 'granted' ? 'text-accent-mint' : state === 'blocked' ? 'text-accent-amber' : 'text-txt-secondary'}`}>
          {state === 'granted' ? t('common:states.on') : state === 'blocked' ? t('mobile:android.blocked') : t('common:states.off')}
        </div>
      </div>
      {children}
    </div>
  );
}

/**
 * What Android lets the app do. The states come from the shell, which resends
 * them when the user returns from the Android settings. The microphone and the
 * camera have no button here: Android is asked when they are first used.
 */
export function AndroidPanel() {
  const { t } = useTranslation(['mobile', 'settings', 'voice']);
  const permissions = useSyncExternalStore(subscribeAndroidHost, getAndroidPermissions);
  if (!permissions) return null;
  const { notifications, microphone, camera, bluetooth } = permissions;

  return (
    <SectionShell title={t('settings:nav.tabs.android')}>
      <PermissionRow label={t('mobile:android.notifications')} hint={t('mobile:android.notificationsHint')} state={notifications}>
        {notifications === 'granted' ? (
          <button
            type="button"
            className={BUTTON}
            onClick={() => showAndroidAlert({ kind: 'dm', title: 'Veyvox', body: t('mobile:android.testBody') })}
          >
            {t('mobile:android.test')}
          </button>
        ) : notifications !== 'blocked' && (
          <button type="button" className={BUTTON} onClick={() => requestAndroidPermission('notifications')}>
            {t('mobile:android.enable')}
          </button>
        )}
      </PermissionRow>
      <PermissionRow label={t('voice:connectionInfo.source.microphone')} hint={t('mobile:android.onUse')} state={microphone} />
      <PermissionRow label={t('settings:voice.video.camera.label')} hint={t('mobile:android.onUse')} state={camera} />
      {bluetooth && (
        <PermissionRow label={t('mobile:android.bluetooth')} hint={t('mobile:android.bluetoothHint')} state={bluetooth}>
          {(bluetooth === 'prompt' || bluetooth === 'denied') && (
            <button type="button" className={BUTTON} onClick={() => requestAndroidPermission('bluetooth')}>
              {t('mobile:android.allow')}
            </button>
          )}
        </PermissionRow>
      )}
      <button type="button" className={`${BUTTON} w-full mt-2 py-2.5 touch:min-h-10`} onClick={openAndroidSettings}>
        {t('mobile:android.openSettings')}
      </button>
    </SectionShell>
  );
}
