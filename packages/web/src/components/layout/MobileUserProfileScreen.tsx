import { useEffect } from 'react';
import { useUIStore } from '../../stores/uiStore';
import { UserProfileModal } from '../modals/UserProfileModal';
import { useMobileScreenVisible } from './MobileScreenVisibility';

/**
 * A profile on the screen stack: the profile dialog over an empty screen. It
 * opens again when a screen pushed over it (a chat started from it) goes away.
 */
export function MobileUserProfileScreen({ params }: { params?: Record<string, string> }) {
  const visible = useMobileScreenVisible();
  const { userId, spaceId, memberUserId } = params ?? {};

  useEffect(() => {
    if (!visible || !userId) return;
    // A profile opened for a space member carries that member, so the dialog
    // can show their roles and read their user from the space.
    const member = spaceId && memberUserId ? { spaceId, userId: memberUserId } : null;
    useUIStore.getState().openModal('userProfile', { userId, member });
  }, [visible, userId, spaceId, memberUserId]);

  return <UserProfileModal />;
}
