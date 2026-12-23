import { useTranslation } from 'react-i18next';
import { usePendingFriendRequests } from '../../hooks/usePendingFriendRequests';
import { UnreadCountBadge } from './UnreadCountBadge';

/** On the home button: the friend requests waiting for an answer. Unread conversations have their own icons (`SidebarDms`). */
export function FriendRequestBadge() {
  const { t } = useTranslation('spaces');
  const pending = usePendingFriendRequests();
  if (pending === 0) return null;
  return <UnreadCountBadge count={pending} label={t('sidebar.friendRequests', { n: pending })} />;
}
