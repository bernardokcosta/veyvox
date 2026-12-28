import { create } from 'zustand';
import { api } from '../api/client';

/**
 * Who a space channel's member list shows: the members who can see the
 * channel (and, for a voice channel, join it), as the server computes them
 * (`GET /api/channels/:id/viewers`, docs/systems/permissions.md,
 * "Who is told what"). The client cannot compute it: it is never sent the
 * role bits and override rows of a space it does not manage.
 *
 * One entry per channel id. An entry turns stale when an event says who can
 * see the channel may have changed (`invalidateChannel`, `invalidateSpace`,
 * `invalidateAll`); the hooks that read it (`hooks/useChannelViewers.ts`) then
 * fetch it again, showing the stale list meanwhile.
 */

/**
 * - `ready`: `userIds` is the list.
 * - `unavailable`: the server gave no list (a refusal or a failed request):
 *   the member list shows every member.
 */
export type ChannelViewersStatus = 'ready' | 'unavailable';

export interface ChannelViewersEntry {
  spaceId: string;
  status: ChannelViewersStatus;
  /** Null when `unavailable`. */
  userIds: ReadonlySet<string> | null;
  /** True once an event may have changed the list; a fetch is then due. */
  stale: boolean;
}

interface ChannelViewersState {
  entries: Record<string, ChannelViewersEntry>;
  /** Fetch the channel's list unless a fresh one is held or a fetch for it is on its way. */
  ensure: (spaceId: string, channelId: string) => void;
  /** The channel's overrides or settings changed. */
  invalidateChannel: (channelId: string) => void;
  /** Roles, a category's overrides, the layout or the roster of the space changed. */
  invalidateSpace: (spaceId: string) => void;
  /** The connection was (re)established: anything may have changed while it was down. */
  invalidateAll: () => void;
  /** The channel is gone, or hidden from the user. */
  remove: (channelId: string) => void;
  reset: () => void;
}

// Outside the state: bookkeeping no component renders.
// `generations` counts the invalidations of each channel; a fetch remembers the
// generation it started at, and its answer is fresh only if no invalidation
// came in between. `inFlight` holds the generation and space of the fetch on
// its way (a first fetch has no entry yet, and an invalidation must reach it).
const generations = new Map<string, number>();
const inFlight = new Map<string, { generation: number; spaceId: string }>();
// Bumped by `reset`: an answer for the previous session is dropped.
let session = 0;

/** Every channel with an entry or a fetch on its way, with its space. */
function knownChannels(entries: Record<string, ChannelViewersEntry>): { channelId: string; spaceId: string }[] {
  const known = new Map<string, string>();
  for (const [channelId, entry] of Object.entries(entries)) known.set(channelId, entry.spaceId);
  for (const [channelId, pending] of inFlight) known.set(channelId, pending.spaceId);
  return [...known].map(([channelId, spaceId]) => ({ channelId, spaceId }));
}

function bump(channelId: string): void {
  generations.set(channelId, (generations.get(channelId) ?? 0) + 1);
}

export const useChannelViewersStore = create<ChannelViewersState>((set, get) => {
  const markStale = (channelIds: readonly string[]): void => {
    if (channelIds.length === 0) return;
    for (const channelId of channelIds) bump(channelId);
    set((state) => {
      const entries = { ...state.entries };
      for (const channelId of channelIds) {
        const entry = entries[channelId];
        if (entry && !entry.stale) entries[channelId] = { ...entry, stale: true };
      }
      return { entries };
    });
  };

  const load = (spaceId: string, channelId: string): void => {
    const generation = generations.get(channelId) ?? 0;
    const startedIn = session;
    inFlight.set(channelId, { generation, spaceId });

    const settle = (next: Omit<ChannelViewersEntry, 'stale'>): void => {
      if (startedIn !== session || inFlight.get(channelId)?.generation !== generation) return;
      inFlight.delete(channelId);
      const fresh = (generations.get(channelId) ?? 0) === generation;
      set((state) => ({ entries: { ...state.entries, [channelId]: { ...next, stale: !fresh } } }));
      // Invalidated while on its way: the answer may predate the change.
      if (!fresh) get().ensure(spaceId, channelId);
    };

    // Through a resolved promise, so a client that throws synchronously
    // settles like a failed request instead of escaping the caller's effect.
    Promise.resolve().then(() => api.channels.viewers(channelId)).then(
      (response) => settle({ spaceId, status: 'ready', userIds: new Set(response.userIds) }),
      (err: unknown) => {
        // A refusal or a 404 means the user lost the channel, whose
        // `channel_deleted` is on its way; a network failure has no list to
        // show either. The member list then shows every member, and the next
        // invalidation tries again.
        console.warn(`[channelViewers] no viewer list for channel ${channelId}:`, err);
        settle({ spaceId, status: 'unavailable', userIds: null });
      },
    );
  };

  return {
    entries: {},

    ensure: (spaceId, channelId) => {
      const generation = generations.get(channelId) ?? 0;
      if (inFlight.get(channelId)?.generation === generation) return;
      const entry = get().entries[channelId];
      if (entry && !entry.stale) return;
      load(spaceId, channelId);
    },

    invalidateChannel: (channelId) => {
      markStale([channelId]);
    },

    invalidateSpace: (spaceId) => {
      markStale(knownChannels(get().entries).filter((known) => known.spaceId === spaceId).map((known) => known.channelId));
    },

    invalidateAll: () => {
      markStale(knownChannels(get().entries).map((known) => known.channelId));
    },

    remove: (channelId) => {
      bump(channelId);
      inFlight.delete(channelId);
      set((state) => {
        if (!(channelId in state.entries)) return state;
        const entries = { ...state.entries };
        delete entries[channelId];
        return { entries };
      });
    },

    reset: () => {
      session += 1;
      generations.clear();
      inFlight.clear();
      set({ entries: {} });
    },
  };
});
