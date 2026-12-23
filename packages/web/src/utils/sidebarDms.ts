import type { DmChannel } from '@veyvox/shared';

/**
 * The direct conversations shown in the space sidebar (dm-system.md,
 * "Conversations in the sidebar"): the ones the user keeps there, in their
 * order, then every other one with unread messages, in the order of the DM
 * list, until it is read. A kept conversation that is closed comes back with
 * the DM list.
 */
export function sidebarDmList(
  dmChannels: readonly DmChannel[],
  kept: readonly string[],
  unread: ReadonlySet<string>,
): Array<{ dm: DmChannel; kept: boolean }> {
  const byId = new Map(dmChannels.map((dm) => [dm.id, dm]));
  const keptSet = new Set(kept);
  return [
    ...kept.flatMap((id) => {
      const dm = byId.get(id);
      return dm ? [{ dm, kept: true }] : [];
    }),
    ...dmChannels.filter((dm) => !keptSet.has(dm.id) && unread.has(dm.id)).map((dm) => ({ dm, kept: false })),
  ];
}
