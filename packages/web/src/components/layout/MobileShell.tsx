import React, { useEffect } from 'react';
import i18n from '../../i18n';
import { useUIStore } from '../../stores/uiStore';
import { useVoiceStore } from '../../stores/voiceStore';
import { useLocation } from 'react-router-dom';
import { useMobileRouteSync } from '../../hooks/useMobileRouteSync';
import { MobileScreenStack } from './MobileScreenStack';
import { MobileBottomNav } from './MobileBottomNav';
import { useSwipeGesture } from '../../hooks/useSwipeGesture';
import { useVisualViewportInset } from '../../hooks/useVisualViewportInset';

import { MobileSpacesScreen } from './MobileSpacesScreen';
import { MobileDmsScreen } from './MobileDmsScreen';
import { MobileYouScreen } from './MobileYouScreen';
import { MobileChatScreen } from './MobileChatScreen';
import { MobileSettingsScreen } from './MobileSettingsScreen';
import { MobileInstancePanel } from './MobileInstancePanel';
import { MobileScreenHeader } from './MobileScreenHeader';
import { TransferIndicator } from './TransferIndicator';
import { MobileVoiceMiniBar } from './MobileVoiceMiniBar';
import { MobileVoiceFullScreen } from './MobileVoiceFullScreen';
import { MobileMembersScreen } from './MobileMembersScreen';
import { MobileGroupDmInfo } from './MobileGroupDmInfo';
import { FriendsPage } from '../chat/FriendsPage';
import { MobileBookmarksScreen } from '../bookmarks/MobileBookmarksScreen';
import { UserProfileModal } from '../modals/UserProfileModal';
import {
  GeneralPanel,
  UpdatesPanel,
  RegistrationPanel,
  StreamingPanel,
  StoragePanel,
  UsersPanel,
  GamesPanel,
  SettingsPanelSuspense,
} from '../modals/lazySettingsPanels';

export const mobileScreenMap: Readonly<Record<string, (params?: Record<string, string>) => React.ReactNode>> = {
  'channel-chat': (params) => <MobileChatScreen params={params} />,
  'friends': () => <FriendsPage mobile />,
  'bookmarks': () => <MobileBookmarksScreen />,
  'settings': () => <MobileSettingsScreen />,
  'settings-account': () => <MobileSettingsScreen initialPanel="account" />,
  'settings-appearance': () => <MobileSettingsScreen initialPanel="appearance" />,
  'settings-voice': () => <MobileSettingsScreen initialPanel="voice" />,
  'settings-privacy': () => <MobileSettingsScreen initialPanel="privacy" />,
  'settings-stickers': () => <MobileSettingsScreen initialPanel="stickers" />,
  'settings-keybinds': () => <MobileSettingsScreen initialPanel="keybinds" />,
  'settings-desktop': () => <MobileSettingsScreen initialPanel="desktop" />,
  'settings-android': () => <MobileSettingsScreen initialPanel="android" />,
  'settings-developer': () => <MobileSettingsScreen initialPanel="developer" />,
  'settings-bots': () => <MobileSettingsScreen initialPanel="bots" />,
  'settings-instance': () => <MobileInstancePanel />,
  'settings-instance-general': () => (
    <div className="flex flex-col h-full bg-surface-base">
      <MobileScreenHeader title={i18n.t('settings:instance.tabs.general')} rightActions={<TransferIndicator />} />
      <div className="flex-1 overflow-y-auto p-4"><SettingsPanelSuspense><GeneralPanel /></SettingsPanelSuspense></div>
    </div>
  ),
  'settings-instance-registration': () => (
    <div className="flex flex-col h-full bg-surface-base">
      <MobileScreenHeader title={i18n.t('settings:instance.tabs.registration')} rightActions={<TransferIndicator />} />
      <div className="flex-1 overflow-y-auto p-4"><SettingsPanelSuspense><RegistrationPanel /></SettingsPanelSuspense></div>
    </div>
  ),
  'settings-instance-streaming': () => (
    <div className="flex flex-col h-full bg-surface-base">
      <MobileScreenHeader title={i18n.t('settings:instance.tabs.streaming')} rightActions={<TransferIndicator />} />
      <div className="flex-1 overflow-y-auto p-4"><SettingsPanelSuspense><StreamingPanel /></SettingsPanelSuspense></div>
    </div>
  ),
  'settings-instance-storage': () => (
    <div className="flex flex-col h-full bg-surface-base">
      <MobileScreenHeader title={i18n.t('settings:instance.tabs.storage')} rightActions={<TransferIndicator />} />
      <div className="flex-1 overflow-y-auto p-4"><SettingsPanelSuspense><StoragePanel /></SettingsPanelSuspense></div>
    </div>
  ),
  'settings-instance-games': () => (
    <div className="flex flex-col h-full bg-surface-base">
      <MobileScreenHeader title={i18n.t('settings:instance.tabs.games')} rightActions={<TransferIndicator />} />
      <div className="flex-1 overflow-y-auto p-4"><SettingsPanelSuspense><GamesPanel /></SettingsPanelSuspense></div>
    </div>
  ),
  'settings-instance-updates': () => (
    <div className="flex flex-col h-full bg-surface-base">
      <MobileScreenHeader title={i18n.t('settings:instance.tabs.updates')} rightActions={<TransferIndicator />} />
      <div className="flex-1 overflow-y-auto p-4"><SettingsPanelSuspense><UpdatesPanel /></SettingsPanelSuspense></div>
    </div>
  ),
  'settings-instance-users': () => (
    <div className="flex flex-col h-full bg-surface-base">
      <MobileScreenHeader title={i18n.t('settings:instance.tabs.users')} rightActions={<TransferIndicator />} />
      <div className="flex-1 overflow-y-auto p-4"><SettingsPanelSuspense><UsersPanel /></SettingsPanelSuspense></div>
    </div>
  ),
  'members': (params) => <MobileMembersScreen params={params} />,
  'group-dm-info': (params) => <MobileGroupDmInfo params={params} />,
  'voice-full': () => <MobileVoiceFullScreen />,
  'user-profile': (params) => {
    // Open the user profile modal with the userId from params
    if (params?.userId) {
      // Set modalData so UserProfileModal can read it. `origin` is the
      // instance whose id `userId` is. A profile opened for a space member
      // carries that member, so the modal can show their roles and read their
      // user from the space rather than the home instance.
      const member = params.spaceId && params.memberUserId
        ? { spaceId: params.spaceId, userId: params.memberUserId }
        : null;
      useUIStore.getState().openModal('userProfile', { userId: params.userId, origin: params.origin ?? '', member });
    }
    return <UserProfileModal />;
  },
};

/** True when running as an installed standalone PWA (iOS Add to Home Screen or display-mode: standalone). */
export function isStandalonePwa(): boolean {
  if (typeof window === 'undefined') return false;
  if ((window.navigator as { standalone?: boolean }).standalone === true) return true;
  return window.matchMedia?.('(display-mode: standalone)').matches === true;
}

export function MobileShell() {
  const mobileScreen = useUIStore((s) => s.mobileScreen);
  const popMobileScreen = useUIStore((s) => s.popMobileScreen);
  const mobileStack = useUIStore((s) => s.mobileStack);
  const currentVoiceChannelId = useVoiceStore((s) => s.currentVoiceChannelId);
  const activeDmCall = useVoiceStore((s) => s.activeDmCall);
  const location = useLocation();

  // Edge swipe back gesture
  useSwipeGesture({
    onSwipeRight: () => {
      if (mobileStack.length > 0) {
        popMobileScreen();
      }
    },
    enabled: mobileStack.length > 0,
  });

  useMobileRouteSync(location.pathname);

  // Sync browser back button with mobile stack
  useEffect(() => {
    const handlePopState = () => {
      if (useUIStore.getState().mobileStack.length > 0) {
        popMobileScreen();
      }
    };
    window.addEventListener('popstate', handlePopState);
    return () => window.removeEventListener('popstate', handlePopState);
  }, [popMobileScreen]);

  const rootScreens: Record<string, React.ReactNode> = {
    spaces: <MobileSpacesScreen />, // i18n-check: allow-literal (object keys, not JSX text)
    dms: <MobileDmsScreen />, // i18n-check: allow-literal (object keys, not JSX text)
    you: <MobileYouScreen />,
  };

  // Size the shell to the visual viewport when the iOS soft keyboard is open
  // so a `position: absolute; bottom: 0` child (the chat composer) lands on
  // the keyboard's top edge — independent of how reliably the
  // `visualViewport.resize` event fires in standalone PWA mode. When the
  // keyboard is closed:
  // - In standalone PWA mode (`viewport-fit=cover`), iOS WebKit's `100dvh`
  //   can stop short of the physical bottom edge, leaving a blank strip below
  //   the bottom nav; `100%` fills the full standalone viewport (`#root` is
  //   `h-full`).
  // - In regular mobile browsers, `100dvh` tracks the collapsing URL bar.
  // `paddingTop: var(--safe-top)` keeps headers clear of the translucent
  // status bar / Dynamic Island in standalone PWA mode (and resolves to 0px
  // when browser chrome is present).
  const { keyboardOpen, height: vvHeight } = useVisualViewportInset();
  const shellHeight = keyboardOpen && vvHeight !== null
    ? `${vvHeight}px`
    : isStandalonePwa()
      ? '100%'
      : 'calc(100*var(--app-dvh))';

  return (
    <div
      data-testid="mobile-shell"
      className="flex flex-col bg-surface-base"
      style={{ height: shellHeight, paddingTop: 'var(--safe-top)' }}
    >
      <MobileScreenStack
        rootScreen={rootScreens[mobileScreen]}
        screenMap={mobileScreenMap}
      />

      {/* Voice mini-bar: shown in a voice channel or a DM call */}
      {(currentVoiceChannelId || activeDmCall) && <MobileVoiceMiniBar />}

      {/* Bottom nav — MobileBottomNav hides itself when stack is non-empty */}
      <MobileBottomNav />
    </div>
  );
}
