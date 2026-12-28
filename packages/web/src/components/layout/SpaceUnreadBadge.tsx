import { useTranslation } from 'react-i18next';
import { isMuteActive } from '@veyvox/shared';
import { useUnreadCountStore } from '../../stores/unreadCountStore';
import { useChatStore } from '../../stores/chatStore';
import { useSpaceStore } from '../../stores/spaceStore';
import { useStoredNotificationSetting } from '../../hooks/useNotificationSettings';
import { useNotificationSettingsStore } from '../../stores/notificationSettingsStore';
import { UnreadCountBadge } from './UnreadCountBadge';

/**
 * The sum of a space's unread mentions (websocket.md, "Unread messages"). Other
 * unread messages show only the dot beside the icon.
 * Only channels the client also holds as unread are summed, so the badge and
 * the unread dot agree; a server without counts shows no badge.
 */
export function SpaceUnreadBadge({ spaceId }: { spaceId: string }) {
  const { t } = useTranslation('spaces');
  const total = useSpaceUnreadTotal(spaceId);
  const setting = useStoredNotificationSetting(spaceId, null);
  // Subscribed so that the end of a timed mute re-renders the badge.
  useNotificationSettingsStore(s => s.clock);
  const muted = isMuteActive(setting, Date.now());
  if (total === 0) return null;
  const label = t('sidebar.space.unreadMentions', { n: total > 99 ? '99+' : total });
  return <UnreadCountBadge count={total} muted={muted} label={label} />;
}

/**
 * The number `SpaceUnreadBadge` shows for a space, 0 when it shows none. The
 * voice indicator shares the badge's corner and stays hidden while this is
 * above 0 (`SpaceVoiceIndicator`).
 */
export function useSpaceUnreadTotal(spaceId: string): number {
  const channelSpaces = useSpaceStore(s => s.channelToSpaceMap);
  const unread = useChatStore(s => s.unreadChannels);
  const mentions = useUnreadCountStore(s => s.mentions);
  let total = 0;
  for (const [channelId, count] of Object.entries(mentions)) {
    if (channelSpaces.get(channelId) === spaceId && unread.has(channelId)) total += count;
  }
  return total;
}
