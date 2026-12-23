import { useEffect } from 'react';
import { useSpaceStore } from '../stores/spaceStore';
import { useChannelViewersStore } from '../stores/channelViewersStore';

// Kept apart from `useChannelViewers.ts` so the mention picker
// (`utils/channelUser.ts`) can use it without importing the chat store.

/**
 * The ids of the members a space channel's member list shows
 * (`stores/channelViewersStore.ts`), fetched from the server when not
 * held or stale:
 * - a set: the list (stale ones included while the next fetch is on its way);
 * - null: no list applies: not a space channel, or the server gave none, so
 *   every member is shown;
 * - undefined: the first fetch is on its way.
 */
export function useChannelViewerIds(channelId: string | null | undefined): ReadonlySet<string> | null | undefined {
  const spaceId = useSpaceStore((s) => (channelId ? s.channelToSpaceMap.get(channelId) : undefined));
  const entry = useChannelViewersStore((s) => (channelId && spaceId ? s.entries[channelId] : undefined));
  const ensure = useChannelViewersStore((s) => s.ensure);

  const due = !!channelId && !!spaceId && (!entry || entry.stale);
  useEffect(() => {
    if (due && channelId && spaceId) ensure(spaceId, channelId);
  }, [due, ensure, spaceId, channelId]);

  if (!channelId || !spaceId) return null;
  if (!entry) return undefined;
  return entry.status === 'ready' ? entry.userIds : null;
}
