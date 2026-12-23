import { and, asc, eq, isNull } from 'drizzle-orm';
import { SIDEBAR_DM_LIMIT } from '@veyvox/shared';
import { getDb, schema } from '../db/index.js';

/**
 * The direct conversations a user keeps in the space sidebar (dm-system.md,
 * "Conversations in the sidebar"). A conversation the user has left, or that
 * was deleted, is never listed.
 */
export function readSidebarDms(userId: string): string[] {
  const s = schema.sidebarDms, m = schema.dmMembers, c = schema.dmChannels;
  return getDb().select({ id: s.dmChannelId }).from(s)
    .innerJoin(m, and(eq(m.dmChannelId, s.dmChannelId), eq(m.userId, s.userId)))
    .innerJoin(c, and(eq(c.id, s.dmChannelId), isNull(c.deletedAt)))
    .where(eq(s.userId, userId)).orderBy(asc(s.position)).all().map((row) => row.id);
}

/** The list a request carries without repeats, or null when it is not one. */
export function parseSidebarDms(input: unknown): string[] | null {
  if (!Array.isArray(input) || input.length > SIDEBAR_DM_LIMIT) return null;
  if (!input.every((id): id is string => typeof id === 'string' && id.length > 0)) return null;
  return [...new Set(input)];
}

/** Replace the list, leaving out what is not a conversation of the user. Returns what is stored. */
export function writeSidebarDms(userId: string, dmChannelIds: string[]): string[] {
  const s = schema.sidebarDms, m = schema.dmMembers;
  getDb().transaction((tx) => {
    tx.delete(s).where(eq(s.userId, userId)).run();
    const mine = new Set(tx.select({ id: m.dmChannelId }).from(m).where(eq(m.userId, userId)).all().map((row) => row.id));
    const rows = dmChannelIds.filter((id) => mine.has(id)).map((dmChannelId, position) => ({ userId, dmChannelId, position }));
    if (rows.length > 0) tx.insert(s).values(rows).run();
  });
  return readSidebarDms(userId);
}
