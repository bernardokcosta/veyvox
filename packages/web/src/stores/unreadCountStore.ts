import { create } from 'zustand';
import { isNewerId } from '../utils/messageIds';

/** The server stops counting here, and so does the client: nobody is shown more. */
const MAX_COUNT = 100;

/**
 * Exact unread counts by native channel or DM ID (websocket.md, "Unread messages"):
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
  /** The newest message in the count: the same one can be in `ready` and arrive after it. */
  countedUntil: Record<string, string>;
  /** Replace the counts with those of `ready`, which go up to these newest messages. */
  hydrate: (counts: Record<string, number>, mentions: Record<string, number>, newest?: ReadonlyMap<string, string>) => void;
  /** Apply a `channel_unread_count`. Without `mentions` those stay as they are. */
  updateCounts: (counts: Record<string, number>, mentions?: Record<string, number>) => void;
  /** One more message, unless it was counted. */
  countMessage: (channelId: string, messageId: string, mentionsUser: boolean) => void;
  reset: () => void;
}

export const useUnreadCountStore = create<UnreadCountState>(set => ({
  counts: {},
  mentions: {},
  countedUntil: {},
  hydrate: (counts, mentions, newest = new Map()) => set({ counts, mentions, countedUntil: Object.fromEntries(newest) }),
  updateCounts: (counts, mentions) => set(state => ({
    counts: { ...state.counts, ...counts },
    ...(mentions ? { mentions: { ...state.mentions, ...mentions } } : {}),
  })),
  countMessage: (channelId, messageId, mentionsUser) => set(state => {
    if (!isNewerId(messageId, state.countedUntil[channelId])) return state;
    const oneMore = (counts: Record<string, number>) => ({ ...counts, [channelId]: Math.min((counts[channelId] ?? 0) + 1, MAX_COUNT) });
    return {
      counts: oneMore(state.counts),
      mentions: mentionsUser ? oneMore(state.mentions) : state.mentions,
      countedUntil: { ...state.countedUntil, [channelId]: messageId },
    };
  }),
  reset: () => set({ counts: {}, mentions: {}, countedUntil: {} }),
}));
