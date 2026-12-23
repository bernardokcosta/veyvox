import { create } from 'zustand';
import { SIDEBAR_DM_LIMIT } from '@veyvox/shared';
import { api } from '../api/client';

/** The conversations the user keeps in the space sidebar (dm-system.md, "Conversations in the sidebar"). */
interface SidebarDmState {
  /** DM channel ids, in order. */
  kept: string[];
  hydrate: (dmChannelIds: string[] | undefined) => void;
  /** Shown at once, and taken back when the server refuses it. */
  setKept: (dmChannelId: string, keep: boolean) => Promise<void>;
  reset: () => void;
}

export const useSidebarDmStore = create<SidebarDmState>((set, get) => ({
  kept: [],
  hydrate: (dmChannelIds) => set({ kept: dmChannelIds ?? [] }),
  setKept: async (dmChannelId, keep) => {
    const before = get().kept;
    const others = before.filter((id) => id !== dmChannelId);
    const next = keep ? [...others, dmChannelId].slice(-SIDEBAR_DM_LIMIT) : others;
    set({ kept: next });
    try {
      // The answer also arrives as `sidebar_dms_updated`, on every device.
      await api.users.setSidebarDms(next);
    } catch (error) {
      if (get().kept === next) set({ kept: before });
      throw error;
    }
  },
  reset: () => set({ kept: [] }),
}));
