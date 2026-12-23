/**
 * Who is in voice in a space, as the space sidebar shows it: the voice icon on
 * a space bubble and the hover card listing the first few people.
 *
 * The source is `voiceStore.voiceUsers` (channel id → user ids), which the
 * server fills for every space the user can see, open or not (websocket.md,
 * "Voice-state assembly"). DM call rooms are not in the channel index and never
 * count.
 */

/** How many people the hover card shows before collapsing the rest into `+N`. */
export const SPACE_VOICE_PREVIEW_LIMIT = 5;

/**
 * Everyone in a voice channel of the space, each once, in the order the voice
 * map lists channels and each channel lists its occupants (join order). The
 * order is stable while nobody joins or leaves, so the card does not reshuffle.
 */
export function spaceVoiceUserIds(
  spaceId: string,
  voiceUsers: ReadonlyMap<string, readonly string[]>,
  channelToSpaceMap: ReadonlyMap<string, string>,
): string[] {
  const seen = new Set<string>();
  const result: string[] = [];
  for (const [channelId, userIds] of voiceUsers) {
    if (channelToSpaceMap.get(channelId) !== spaceId) continue;
    for (const userId of userIds) {
      if (seen.has(userId)) continue;
      seen.add(userId);
      result.push(userId);
    }
  }
  return result;
}

/** Whether anyone is in a voice channel of the space. Stops at the first occupant found. */
export function spaceHasVoiceUsers(
  spaceId: string,
  voiceUsers: ReadonlyMap<string, readonly string[]>,
  channelToSpaceMap: ReadonlyMap<string, string>,
): boolean {
  for (const [channelId, userIds] of voiceUsers) {
    if (userIds.length > 0 && channelToSpaceMap.get(channelId) === spaceId) {
      return true;
    }
  }
  return false;
}

/**
 * The people the card shows and how many it leaves out: at most `limit`
 * shown, and `overflow` is the rest (`total - limit`), zero when all fit.
 */
export function splitVoicePreview(
  userIds: readonly string[],
  limit: number = SPACE_VOICE_PREVIEW_LIMIT,
): { shown: string[]; overflow: number } {
  const shown = userIds.slice(0, Math.max(0, limit));
  return { shown, overflow: userIds.length - shown.length };
}
