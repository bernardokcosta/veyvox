import { useMemo } from 'react';
import { useChatStore } from '../stores/chatStore';
import { useSpaceStore } from '../stores/spaceStore';
import { useUnreadCountStore } from '../stores/unreadCountStore';
import { usePendingFriendRequests } from './usePendingFriendRequests';

/**
 * The number on the app's icon: what waits for the user, not everything
 * unread (docs/systems/sounds.md, "App badge"). Direct messages, mentions in
 * spaces, and friend requests; the same numbers as the sidebar's badges.
 */
export function useAppBadgeCount(): number {
  const dmChannels = useSpaceStore((s) => s.dmChannels);
  const unread = useChatStore((s) => s.unreadChannels);
  const counts = useUnreadCountStore((s) => s.counts);
  const mentions = useUnreadCountStore((s) => s.mentions);
  const friendRequests = usePendingFriendRequests();
  const waiting = useMemo(() => {
    let total = 0;
    // A conversation that was not counted yet still holds something: one.
    for (const { id } of dmChannels) if (unread.has(id)) total += counts[id] ?? 1;
    for (const [id, count] of Object.entries(mentions)) if (unread.has(id)) total += count;
    return total;
  }, [dmChannels, unread, counts, mentions]);
  return waiting + friendRequests;
}
