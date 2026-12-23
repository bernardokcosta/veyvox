import { create } from 'zustand';

interface JoinRequestState {
  /** Counts, per space, the events that may have changed its pending requests. */
  revisions: Record<string, number>;
  changed: (spaceId: string) => void;
}

/** Tells an open list of join requests to load again. It holds no request itself. */
export const useJoinRequestStore = create<JoinRequestState>((set) => ({
  revisions: {},
  changed: (spaceId) => set((s) => ({ revisions: { ...s.revisions, [spaceId]: (s.revisions[spaceId] ?? 0) + 1 } })),
}));
