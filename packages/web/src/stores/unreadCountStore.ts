import { create } from 'zustand';

/**
 * Exact unread counts by native channel or DM ID (websocket.md, "Unread counts"):
 * every unread message in `counts`, those that mention the user in `mentions`
 * (space channels only).
 * The instance stops counting at 100, which reads "100 or more"; the badges
 * show anything above 99 as "99+".
 *
 * A missing ID means it has not been counted yet (created or made visible
 * after ready); its badge stays hidden and unread dots work as before.
 */
interface UnreadCountState {
  counts: Record<string, number>;
  mentions: Record<string, number>;
  /** Replace the counts with the `ready` snapshot, or drop them when the snapshot has none. */
  hydrate: (counts: Record<string, number> | undefined, mentions?: Record<string, number>) => void;
  /** Apply a `channel_unread_count`. Without `mentions` those stay as they are. */
  updateCounts: (counts: Record<string, number>, mentions?: Record<string, number>) => void;
  reset: () => void;
}

export const useUnreadCountStore = create<UnreadCountState>(set => ({
  counts: {},
  mentions: {},
  hydrate: (counts, mentions) => set({ counts: counts ?? {}, mentions: mentions ?? {} }),
  updateCounts: (counts, mentions) => set(state => ({
    counts: { ...state.counts, ...counts },
    ...(mentions ? { mentions: { ...state.mentions, ...mentions } } : {}),
  })),
  reset: () => set({ counts: {}, mentions: {} }),
}));
