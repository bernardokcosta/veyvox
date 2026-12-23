import { and, eq, inArray, isNull, or } from 'drizzle-orm';
import {
  resolveChannelNotificationPolicy,
  type DmMessageWithUser,
  type MessageWithUser,
  type NotificationSetting,
  type User,
  type UserStatus,
} from '@veyvox/shared';
import { OWNER_MENTION_ID, splitMentions } from '@veyvox/shared/src/mentions.js';
import { isAlertAllowed, isMessageAlert, withoutMarkdownMarks, type AlertKind } from '@veyvox/shared/src/messageAlerts.js';
import { stickerUrl } from '@veyvox/shared/src/stickers.js';
import { webhookCardText } from '@veyvox/shared/src/webhookCards.js';
import { config } from '../config.js';
import { getDb, schema } from '../db/index.js';
import { rowToNotificationSetting } from '../utils/notificationSettingRow.js';
import { computePermissions, PermissionBits } from '../utils/permissions.js';
import { batchInArray } from '../utils/sqlBatch.js';
import { pushToUsers, type PushDelivery } from './sender.js';
import { pushUsersAmong, pushUsersInSpace } from './subscriptions.js';

/**
 * What the server pushes, and to whom (docs/systems/push.md, "What is
 * pushed"). The rule is the open client's (`messageAlerts`), so a browser is
 * told of exactly what the app would have alerted for, and nothing of a
 * channel its user cannot read. Each trigger runs after the event was stored
 * and broadcast, and never delays or fails what caused it.
 */

/** Well under the 4 KiB a push may carry, and about what a notification shows. */
const TEXT_LENGTH = 200;
const NAME_LENGTH = 80;

const DAY_SECONDS = 24 * 60 * 60;
const SPACE_DELIVERY: PushDelivery = { ttlSeconds: DAY_SECONDS, urgency: 'normal', collapse: true };
const DM_DELIVERY: PushDelivery = { ttlSeconds: DAY_SECONDS, urgency: 'high', collapse: true };
const FRIEND_DELIVERY: PushDelivery = { ttlSeconds: 7 * DAY_SECONDS, urgency: 'normal' };
/** Kept a little shorter than the ring itself. */
const RING_DELIVERY: PushDelivery = { ttlSeconds: 45, urgency: 'high', collapse: true };
const MISSED_DELIVERY: PushDelivery = { ttlSeconds: DAY_SECONDS, urgency: 'normal', collapse: true };

function clip(text: string, length: number): string {
  // By code point, so an emoji is never cut in half.
  const chars = [...text];
  return chars.length > length ? `${chars.slice(0, length - 1).join('')}…` : text;
}

function nameOf(user: Pick<User, 'displayName' | 'username'> | null | undefined): string {
  return clip(user?.displayName || user?.username || '?', NAME_LENGTH);
}

/** The names behind the mention tokens of a text, as the space shows them. */
function mentionNames(userIds: string[], roleIds: string[], spaceId: string | null): Map<string, string> {
  const db = getDb();
  const names = new Map<string, string>();
  if (userIds.length > 0) {
    for (const row of db.select({ id: schema.users.id, displayName: schema.users.displayName, username: schema.users.username })
      .from(schema.users).where(inArray(schema.users.id, userIds)).all()) names.set(row.id, row.displayName || row.username);
  }
  if (spaceId === null) return names;
  if (userIds.length > 0) {
    for (const row of db.select({ id: schema.spaceMembers.userId, nickname: schema.spaceMembers.nickname }).from(schema.spaceMembers)
      .where(and(eq(schema.spaceMembers.spaceId, spaceId), inArray(schema.spaceMembers.userId, userIds))).all()) {
      if (row.nickname) names.set(row.id, row.nickname);
    }
  }
  if (roleIds.length > 0) {
    for (const row of db.select({ id: schema.roles.id, name: schema.roles.name }).from(schema.roles)
      .where(and(eq(schema.roles.spaceId, spaceId), inArray(schema.roles.id, roleIds))).all()) names.set(`&${row.id}`, row.name);
    const title = db.select({ title: schema.spaces.ownerTitle }).from(schema.spaces).where(eq(schema.spaces.id, spaceId)).get()?.title;
    if (title) names.set(`&${OWNER_MENTION_ID}`, title);
  }
  return names;
}

/** The text of a message as a notification shows it: names for mentions, no Markdown, cut short. */
export function pushText(message: Pick<MessageWithUser | DmMessageWithUser, 'content' | 'embeds'>, spaceId: string | null): { text: string | null; sticker: boolean } {
  if (message.content && stickerUrl(message.content) !== null) return { text: null, sticker: true };
  const content = message.content?.trim() || webhookCardText(message.embeds);
  // Only what can still show is resolved: a long text of mentions costs no more than a short one.
  const parts = splitMentions(content.slice(0, TEXT_LENGTH * 4));
  const names = mentionNames(
    [...new Set(parts.flatMap((part) => (part.kind === 'user' ? [part.userId] : [])))],
    [...new Set(parts.flatMap((part) => (part.kind === 'role' ? [part.roleId] : [])))],
    spaceId,
  );
  const text = parts.map((part) => {
    if (part.kind === 'text') return withoutMarkdownMarks(part.text);
    if (part.kind === 'everyone') return part.token;
    return `@${names.get(part.kind === 'user' ? part.userId : `&${part.roleId}`) ?? '…'}`;
  }).join('').trim();
  return { text: text ? clip(text, TEXT_LENGTH) : null, sticker: false };
}

/** Those of `userIds` whose chosen status lets this kind of alert through. */
function notDisturbing(userIds: string[], kind: AlertKind): string[] {
  const rows = batchInArray(userIds, (chunk) => getDb().select({ id: schema.users.id, chosenStatus: schema.users.chosenStatus })
    .from(schema.users).where(inArray(schema.users.id, chunk)).all());
  return rows.filter((row) => isAlertAllowed(kind, row.chosenStatus as UserStatus)).map((row) => row.id);
}

/** Runs after the current request, and never throws into it. */
function later(task: () => void): void {
  if (!config.webPushEnabled) return;
  setImmediate(() => {
    try {
      task();
    } catch (err) {
      console.error('[push] Could not prepare a push:', err instanceof Error ? err.message : 'unknown error');
    }
  });
}

const READ_BITS = PermissionBits.VIEW_CHANNEL | PermissionBits.READ_MESSAGE_HISTORY;

/** The members of `userIds` a channel message alerts by their settings, and who may read it. */
function alertedMembers(userIds: string[], spaceId: string, channelId: string, message: MessageWithUser): string[] {
  const db = getDb();
  const n = schema.notificationSettings, r = schema.memberRoles;
  const settings = batchInArray(userIds, (chunk) => db.select().from(n).where(and(
    inArray(n.userId, chunk), eq(n.spaceId, spaceId), or(isNull(n.channelId), eq(n.channelId, channelId)),
  )).all());
  const spaceSettings = new Map<string, NotificationSetting>(), channelSettings = new Map<string, NotificationSetting>();
  for (const row of settings) (row.channelId === null ? spaceSettings : channelSettings).set(row.userId, rowToNotificationSetting(row));
  const roles = new Map<string, string[]>();
  if ((message.mentionRoleIds?.length ?? 0) > 0) {
    for (const row of batchInArray(userIds, (chunk) => db.select({ userId: r.userId, roleId: r.roleId }).from(r)
      .where(and(eq(r.spaceId, spaceId), inArray(r.userId, chunk))).all())) {
      roles.set(row.userId, [...(roles.get(row.userId) ?? []), row.roleId]);
    }
  }
  const ownerId = db.select({ ownerId: schema.spaces.ownerId }).from(schema.spaces).where(eq(schema.spaces.id, spaceId)).get()?.ownerId;
  const now = Date.now();
  return userIds.filter((userId) => {
    const alerts = isMessageAlert({
      authoredBySelf: message.userId === userId,
      myId: userId,
      myRoleIds: roles.get(userId) ?? [],
      ownsSpace: ownerId === userId,
      isDmChannel: false,
      content: message.content,
      mentionEveryone: message.mentionEveryone,
      mentionRoleIds: message.mentionRoleIds,
      allChannels: false,
      notification: resolveChannelNotificationPolicy(spaceSettings.get(userId) ?? null, channelSettings.get(userId) ?? null, now),
    });
    if (!alerts) return false;
    const perms = computePermissions(userId, spaceId, channelId);
    return (perms & PermissionBits.ADMINISTRATOR) !== 0n || (perms & READ_BITS) === READ_BITS;
  });
}

/** A message was posted in a space channel, by a member, a bot or a webhook. */
export function pushSpaceMessage(spaceId: string, channelId: string, message: MessageWithUser): void {
  if (message.type === 'system') return;
  later(() => {
    const subscribed = pushUsersInSpace(spaceId);
    if (subscribed.length === 0) return;
    const recipients = alertedMembers(notDisturbing(subscribed, 'message'), spaceId, channelId, message);
    if (recipients.length === 0) return;
    const db = getDb();
    const space = db.select({ name: schema.spaces.name }).from(schema.spaces).where(eq(schema.spaces.id, spaceId)).get();
    const channel = db.select({ name: schema.channels.name }).from(schema.channels).where(eq(schema.channels.id, channelId)).get();
    if (!space || !channel) return;
    const nickname = db.select({ nickname: schema.spaceMembers.nickname }).from(schema.spaceMembers)
      .where(and(eq(schema.spaceMembers.spaceId, spaceId), eq(schema.spaceMembers.userId, message.userId))).get()?.nickname;
    pushToUsers(recipients, {
      v: 1, kind: 'message', tag: `msg:${channelId}`, id: message.id, channelId, spaceId,
      authorName: nickname ? clip(nickname, NAME_LENGTH) : nameOf(message.user),
      channelName: clip(channel.name, NAME_LENGTH),
      spaceName: clip(space.name, NAME_LENGTH),
      ...pushText(message, spaceId),
    }, SPACE_DELIVERY);
  });
}

/** The other members of a conversation who may be pushed to. */
function dmRecipients(dmChannelId: string, exceptUserId: string, kind: AlertKind): string[] {
  const members = getDb().select({ userId: schema.dmMembers.userId }).from(schema.dmMembers)
    .where(eq(schema.dmMembers.dmChannelId, dmChannelId)).all()
    .map((row) => row.userId).filter((userId) => userId !== exceptUserId);
  const subscribed = members.length > 0 ? pushUsersAmong(members) : [];
  return subscribed.length > 0 ? notDisturbing(subscribed, kind) : [];
}

/** A direct message was written. System lines (a rename, a new member) are not pushed. */
export function pushDmMessage(dmChannelId: string, message: DmMessageWithUser): void {
  if (message.type === 'system') return;
  later(() => {
    const recipients = dmRecipients(dmChannelId, message.userId, 'message');
    if (recipients.length === 0) return;
    const dm = getDb().select({ ownerId: schema.dmChannels.ownerId, name: schema.dmChannels.name }).from(schema.dmChannels)
      .where(and(eq(schema.dmChannels.id, dmChannelId), isNull(schema.dmChannels.deletedAt))).get();
    if (!dm) return;
    pushToUsers(recipients, {
      v: 1, kind: 'message', tag: `msg:${dmChannelId}`, id: message.id, channelId: dmChannelId, spaceId: null,
      authorName: nameOf(message.user),
      channelName: dm.ownerId !== null && dm.name ? clip(dm.name, NAME_LENGTH) : null,
      spaceName: null,
      ...pushText(message, null),
    }, DM_DELIVERY);
  });
}

export function pushFriendRequest(toUserId: string, from: Pick<User, 'id' | 'displayName' | 'username'>): void {
  later(() => {
    const subscribed = pushUsersAmong([toUserId]);
    if (subscribed.length === 0) return;
    pushToUsers(notDisturbing(subscribed, 'friend_request'), {
      v: 1, kind: 'friend_request', tag: `friend:${from.id}`, fromName: nameOf(from),
    }, FRIEND_DELIVERY);
  });
}

function pushCall(kind: 'incoming_call' | 'missed_call', dmChannelId: string, callerId: string, answeredBy: ReadonlySet<string>, delivery: PushDelivery): void {
  later(() => {
    const recipients = dmRecipients(dmChannelId, callerId, 'incoming_call').filter((userId) => !answeredBy.has(userId));
    if (recipients.length === 0) return;
    const caller = getDb().select({ displayName: schema.users.displayName, username: schema.users.username })
      .from(schema.users).where(eq(schema.users.id, callerId)).get();
    pushToUsers(recipients, { v: 1, kind, tag: `call:${dmChannelId}`, channelId: dmChannelId, callerName: nameOf(caller) }, delivery);
  });
}

/** A direct call started ringing. */
export function pushIncomingCall(dmChannelId: string, callerId: string): void {
  pushCall('incoming_call', dmChannelId, callerId, new Set(), RING_DELIVERY);
}

/** The ring ended with nobody answering: replaces the notification of the ring. */
export function pushMissedCall(dmChannelId: string, callerId: string, declined: ReadonlySet<string>): void {
  pushCall('missed_call', dmChannelId, callerId, new Set(declined), MISSED_DELIVERY);
}
