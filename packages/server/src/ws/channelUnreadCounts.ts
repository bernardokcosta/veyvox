import type { MessageWithUser, ServerEvent } from '@veyvox/shared';
import { massMentionFields, parseMentions, type ParsedMentions } from '@veyvox/shared/src/mentions.js';
import { mentionReaches, type MentionSuppression } from '@veyvox/shared/src/messageAlerts.js';
import { and, desc, eq, inArray, isNull, ne, sql } from 'drizzle-orm';
import { getDb, schema } from '../db/index.js';
import { computePermissions, PermissionBits } from '../utils/permissions.js';
import { userWrittenMessages } from '../db/userWrittenMessages.js';
import { notDmPinNotice } from '../db/dmPinNotices.js';
import { batchInArray } from '../utils/sqlBatch.js';

/**
 * Exact unread message counts for the sidebar badges (websocket.md,
 * "Unread counts").
 *
 * A count is the number of messages in a channel or DM after the user's
 * persisted read cursor, leaving out the user's own. It stops at
 * UNREAD_COUNT_CAP: the badges show anything above 99 as "99+", so a value of
 * UNREAD_COUNT_CAP reads "this many or more". The cap also bounds the work:
 * each count walks at most that many entries of idx_messages_channel_unread
 * (or idx_dm_messages_channel_unread), however long the channel is.
 */
export const UNREAD_COUNT_CAP = 100;

/**
 * How many unread messages with an '@' a mention count reads, newest first.
 * They come from idx_messages_channel_mentions, which holds no others, so a
 * mention far down a long backlog still counts and a channel without mentions
 * costs one index lookup.
 */
const MENTION_SCAN_CAP = 500;

/** A channel's count is shown only to a user who can see it and read its history. */
export function canCountUnread(perms: bigint): boolean {
  if ((perms & PermissionBits.ADMINISTRATOR) !== 0n) return true;
  const needed = PermissionBits.VIEW_CHANNEL | PermissionBits.READ_MESSAGE_HISTORY;
  return (perms & needed) === needed;
}

function readCursor(userId: string, channelId: string): string {
  const row = getDb().select({ id: schema.readStates.lastReadMessageId })
    .from(schema.readStates)
    .where(and(eq(schema.readStates.userId, userId), eq(schema.readStates.channelId, channelId)))
    .get();
  return row?.id ?? '0';
}

// Message ids are decimal snowflakes stored as TEXT, and their length grows
// over time, so they are compared as numbers. `CAST(... AS INTEGER)` is
// written exactly as in the index definition: SQLite matches an index
// expression only when the type name has the same case.

/**
 * Messages members wrote in space channel `channelId` after `cursor` by anyone
 * but `userId`, up to the cap. A system row (a poke) is not counted; a
 * webhook's message, whose author column is null, is (hence `IS NOT`).
 */
export function countChannelUnread(userId: string, channelId: string, cursor: string): number {
  const db = getDb();
  const unread = db.select({ one: sql<number>`1`.as('one') }).from(schema.messages).where(and(
    eq(schema.messages.channelId, channelId),
    sql`CAST(${schema.messages.id} AS INTEGER) > CAST(${cursor} AS INTEGER)`,
    sql`${schema.messages.userId} IS NOT ${userId}`,
    userWrittenMessages(),
  )).limit(UNREAD_COUNT_CAP).as('unread');
  return db.select({ count: sql<number>`count(*)` }).from(unread).get()?.count ?? 0;
}

/** What decides whether a message mentions the reader in one space. */
interface MentionContext extends MentionSuppression {
  roleIds: string[];
  ownsSpace: boolean;
}

function mentionContext(userId: string, spaceId: string): MentionContext {
  const db = getDb();
  const r = schema.memberRoles, n = schema.notificationSettings;
  const setting = db.select({ everyone: n.suppressEveryone, roles: n.suppressRoles }).from(n)
    .where(and(eq(n.userId, userId), eq(n.spaceId, spaceId), isNull(n.channelId))).get();
  return {
    roleIds: db.select({ id: r.roleId }).from(r).where(and(eq(r.userId, userId), eq(r.spaceId, spaceId))).all().map((row) => row.id),
    ownsSpace: db.select({ ownerId: schema.spaces.ownerId }).from(schema.spaces).where(eq(schema.spaces.id, spaceId)).get()?.ownerId === userId,
    suppressEveryone: setting?.everyone === 1,
    suppressRoles: setting?.roles === 1,
  };
}

/** Reads a space's context once, and only when a message there has a token to judge. */
function mentionContexts(userId: string): (spaceId: string) => MentionContext {
  const known = new Map<string, MentionContext>();
  return (spaceId) => {
    let context = known.get(spaceId);
    if (!context) known.set(spaceId, context = mentionContext(userId, spaceId));
    return context;
  };
}

/**
 * Unread messages of a space channel that mention `userId`: a `<@id>`, a role
 * they hold or `@everyone`, less what they suppressed in the space
 * (`mentionReaches`). A webhook's role mentions are the ones stored on
 * delivery, and its `@everyone` is text (webhooks.md, "Mentions").
 */
export function countChannelMentions(
  userId: string, spaceId: string, channelId: string, cursor: string, contextOf = mentionContexts(userId),
): number {
  const m = schema.messages, w = schema.webhookMessages;
  const rows = getDb().select({ content: m.content, userId: m.userId, webhookRoleIds: w.mentionRoleIds }).from(m)
    .leftJoin(w, eq(w.messageId, m.id))
    .where(and(
      eq(m.channelId, channelId),
      sql`CAST(${m.id} AS INTEGER) > CAST(${cursor} AS INTEGER)`,
      sql`instr(${m.content}, '@') > 0`,
      sql`${m.userId} IS NOT ${userId}`,
      userWrittenMessages(),
    ))
    .orderBy(desc(sql`CAST(${m.id} AS INTEGER)`)).limit(MENTION_SCAN_CAP).all();
  let mentions = 0;
  const token = `<@${userId}>`;
  for (const row of rows) {
    // Most of them mention someone else: a substring settles those without parsing.
    if (!row.content?.includes(token) && !row.content?.includes('<@&') && !/@(everyone|here)/.test(row.content ?? '')) continue;
    const stamps = row.userId === null
      ? { mentionEveryone: false, mentionRoleIds: row.webhookRoleIds ?? [] }
      : massMentionFields(row.content);
    const { roleIds, ownsSpace, ...suppression } = contextOf(spaceId);
    if (mentionReaches({ myId: userId, myRoleIds: roleIds, ownsSpace, content: row.content, ...stamps }, suppression)) mentions += 1;
    if (mentions === UNREAD_COUNT_CAP) break;
  }
  return mentions;
}

/**
 * Messages in DM `dmChannelId` after `cursor` by anyone but `userId`, up to
 * the cap. A pin notice is not counted; every other system row is.
 */
export function countDmUnread(userId: string, dmChannelId: string, cursor: string): number {
  const db = getDb();
  const unread = db.select({ one: sql<number>`1`.as('one') }).from(schema.dmMessages).where(and(
    eq(schema.dmMessages.dmChannelId, dmChannelId),
    sql`CAST(${schema.dmMessages.id} AS INTEGER) > CAST(${cursor} AS INTEGER)`,
    ne(schema.dmMessages.userId, userId),
    notDmPinNotice(),
  )).limit(UNREAD_COUNT_CAP).as('unread');
  return db.select({ count: sql<number>`count(*)` }).from(unread).get()?.count ?? 0;
}

/**
 * The `ready` snapshot. `channelIds` are the space channels the caller
 * already found countable (`canCountUnread` on the permissions it computed),
 * `dmChannelIds` the open DMs in the payload, `cursors` the user's read
 * states. Every listed id gets an entry, zero included, so the client can
 * tell a read channel from one this instance did not count.
 */
export function readyUnreadCounts(
  userId: string,
  channelIds: readonly string[],
  dmChannelIds: readonly string[],
  cursors: ReadonlyMap<string, string>,
): Record<string, number> {
  const counts: Record<string, number> = {};
  for (const id of channelIds) counts[id] = countChannelUnread(userId, id, cursors.get(id) ?? '0');
  for (const id of dmChannelIds) counts[id] = countDmUnread(userId, id, cursors.get(id) ?? '0');
  return counts;
}

/**
 * The mention counts of the `ready` snapshot: an entry for each of
 * `channelIds`, all of which `readyUnreadCounts` counted into `counts`.
 */
export function readyMentionCounts(
  userId: string,
  channelIds: readonly string[],
  counts: Readonly<Record<string, number>>,
  cursors: ReadonlyMap<string, string>,
): Record<string, number> {
  const mentions: Record<string, number> = Object.fromEntries(channelIds.map((id) => [id, 0]));
  const c = schema.channels;
  const unread = batchInArray(channelIds.filter((id) => (counts[id] ?? 0) > 0), (chunk) => getDb()
    .select({ id: c.id, spaceId: c.spaceId }).from(c).where(inArray(c.id, chunk)).all());
  const contextOf = mentionContexts(userId);
  for (const { id, spaceId } of unread) mentions[id] = countChannelMentions(userId, spaceId, id, cursors.get(id) ?? '0', contextOf);
  return mentions;
}

/**
 * Counts for one space channel. `perms` are the user's permissions in it when
 * the caller has them (a channel fan-out computes them to pick the
 * audience); otherwise they are computed here. A channel the user may not
 * read counts zero, so a badge clears when access is lost. With `mentions`
 * false the mention count is left out, unless it is known to be zero.
 */
function spaceChannelCount(userId: string, channelId: string, perms: bigint | undefined, mentions = true): ServerEvent | null {
  const spaceId = spaceOf(channelId);
  if (spaceId === null) return null;
  const readable = canCountUnread(perms ?? computePermissions(userId, spaceId, channelId));
  const cursor = readable ? readCursor(userId, channelId) : '0';
  const count = readable ? countChannelUnread(userId, channelId, cursor) : 0;
  const mentionCount = count === 0 ? 0 : mentions ? countChannelMentions(userId, spaceId, channelId, cursor) : null;
  return {
    type: 'channel_unread_count',
    counts: { [channelId]: count },
    ...(mentionCount === null ? {} : { mentionCounts: { [channelId]: mentionCount } }),
  };
}

/** The mentions of a new message, read once for all its recipients. */
const mentionsOf = new WeakMap<MessageWithUser, ParsedMentions>();

/** Whether a new message can have moved the user's mention count. A mass mention can: their roles decide. */
function mayMention(userId: string, message: MessageWithUser): boolean {
  if (message.mentionEveryone || (message.mentionRoleIds?.length ?? 0) > 0) return true;
  if (!message.content?.includes('<@')) return false;
  let parsed = mentionsOf.get(message);
  if (!parsed) mentionsOf.set(message, parsed = parseMentions(message.content));
  return parsed.userIds.has(userId);
}

/** The mention count after an edit, which can add or remove one. Null when the user has read the message. */
function editedMentions(userId: string, message: MessageWithUser, perms: bigint | undefined): ServerEvent | null {
  const { id, channelId } = message;
  if (message.userId === userId) return null;
  const cursor = readCursor(userId, channelId);
  if (BigInt(id) <= BigInt(cursor)) return null;
  const spaceId = spaceOf(channelId);
  if (spaceId === null || !canCountUnread(perms ?? computePermissions(userId, spaceId, channelId))) return null;
  return { type: 'channel_unread_count', counts: {}, mentionCounts: { [channelId]: countChannelMentions(userId, spaceId, channelId, cursor) } };
}

/** The mention counts of a space after the user changed what it suppresses. */
function spaceMentions(userId: string, spaceId: string): ServerEvent {
  const c = schema.channels;
  const mentionCounts: Record<string, number> = {};
  const contextOf = mentionContexts(userId);
  for (const { id } of getDb().select({ id: c.id }).from(c).where(eq(c.spaceId, spaceId)).all()) {
    if (!canCountUnread(computePermissions(userId, spaceId, id))) continue;
    mentionCounts[id] = countChannelMentions(userId, spaceId, id, readCursor(userId, id), contextOf);
  }
  return { type: 'channel_unread_count', counts: {}, mentionCounts };
}

/** Count for one DM, only while the user is an open member of a live conversation. */
function dmCount(userId: string, dmChannelId: string): number | null {
  const membership = getDb().select({ id: schema.dmMembers.dmChannelId })
    .from(schema.dmMembers)
    .innerJoin(schema.dmChannels, eq(schema.dmChannels.id, schema.dmMembers.dmChannelId))
    .where(and(
      eq(schema.dmMembers.dmChannelId, dmChannelId),
      eq(schema.dmMembers.userId, userId),
      eq(schema.dmMembers.closed, 0),
      isNull(schema.dmChannels.deletedAt),
    ))
    .get();
  if (!membership) return null;
  return countDmUnread(userId, dmChannelId, readCursor(userId, dmChannelId));
}

/** The space of a channel, null for a DM. */
function spaceOf(channelId: string): string | null {
  return getDb().select({ spaceId: schema.channels.spaceId })
    .from(schema.channels).where(eq(schema.channels.id, channelId)).get()?.spaceId ?? null;
}

function dmCountEvent(channelId: string, count: number | null): ServerEvent | null {
  return count === null ? null : { type: 'channel_unread_count', counts: { [channelId]: count } };
}

/**
 * The `channel_unread_count` that follows `event` on the same socket, or
 * null when the event does not change what the user has unread.
 *
 * Only events that move a count are followed: a new or deleted message, a
 * read cursor moved by the user (here or, for a DM, relayed from a peer as
 * `channel_ack`), a channel whose visibility was recomputed, a DM that opened
 * for the user, and what only moves mentions: an edit, and a change of what the
 * user suppresses in a space. A new channel has nothing to count, and a deleted or
 * closed one leaves the sidebar with its row.
 */
export function unreadCountFollowUp(userId: string, event: ServerEvent, channelPerms?: bigint): ServerEvent | null {
  switch (event.type) {
    case 'message_created':
      return spaceChannelCount(userId, event.message.channelId, channelPerms, mayMention(userId, event.message));
    case 'message_updated':
      return editedMentions(userId, event.message, channelPerms);
    case 'message_deleted':
      return spaceChannelCount(userId, event.channelId, channelPerms);
    case 'channel_updated':
      return spaceChannelCount(userId, event.channel.id, channelPerms);
    case 'notification_settings_updated':
      return event.setting.channelId === null ? spaceMentions(userId, event.setting.spaceId) : null;
    case 'dm_message_created':
      return dmCountEvent(event.message.dmChannelId, dmCount(userId, event.message.dmChannelId));
    case 'dm_message_deleted':
      return dmCountEvent(event.dmChannelId, dmCount(userId, event.dmChannelId));
    case 'dm_channel_created':
      return dmCountEvent(event.dmChannel.id, dmCount(userId, event.dmChannel.id));
    case 'channel_ack':
    case 'mark_unread':
      return spaceChannelCount(userId, event.channelId, undefined) ?? dmCountEvent(event.channelId, dmCount(userId, event.channelId));
    default:
      return null;
  }
}
