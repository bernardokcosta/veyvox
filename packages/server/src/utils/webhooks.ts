import { createHash, randomBytes, timingSafeEqual } from 'node:crypto';
import { eq, inArray } from 'drizzle-orm';
import type { ChannelWebhook } from '@veyvox/shared';
import { getDb, schema } from '../db/index.js';
import { hasPermission, PermissionBits } from './permissions.js';

/**
 * Incoming webhook tokens and rows (docs/systems/webhooks.md). The token is
 * handled as a bot token is (botTokens.ts): 32 random bytes shown once, only
 * the SHA-256 stored, compared in constant time. The webhook's own id is
 * already in the URL and finds the row, so the token carries no id.
 */

export type WebhookRow = typeof schema.webhooks.$inferSelect;

/** Lets secret scanners, and people, recognise a leaked token. */
const WEBHOOK_TOKEN_PREFIX = 'bsw_';

/** Seeing and changing a channel's webhooks. */
export const MANAGE_WEBHOOK_BITS = PermissionBits.VIEW_CHANNEL | PermissionBits.MANAGE_WEBHOOKS;
/** Holding a URL that posts: whoever issues one must be able to post there themselves. */
export const ISSUE_WEBHOOK_BITS = MANAGE_WEBHOOK_BITS | PermissionBits.SEND_MESSAGES;

function hashToken(token: string): Buffer {
  return createHash('sha256').update(token).digest();
}

/** A new token and what to store of it. */
export function newWebhookToken(): { token: string; tokenHash: string } {
  const token = WEBHOOK_TOKEN_PREFIX + randomBytes(32).toString('base64url');
  return { token, tokenHash: hashToken(token).toString('hex') };
}

/** The webhook `token` belongs to, or null for an unknown id and a wrong token alike. */
export function findWebhookByToken(id: string, token: string): WebhookRow | null {
  const row = getDb().select().from(schema.webhooks).where(eq(schema.webhooks.id, id)).get();
  if (!row) return null;
  const stored = Buffer.from(row.tokenHash, 'hex');
  const given = hashToken(token);
  return stored.length === given.length && timingSafeEqual(stored, given) ? row : null;
}

/** Whether whoever issued the current token could still issue it, which every delivery needs. */
export function webhookIssuerAllowed(row: WebhookRow, spaceId: string): boolean {
  const issuer = getDb().select({ isDeleted: schema.users.isDeleted }).from(schema.users)
    .where(eq(schema.users.id, row.issuerId)).get();
  return issuer !== undefined && issuer.isDeleted !== 1 && hasPermission(row.issuerId, spaceId, ISSUE_WEBHOOK_BITS, row.channelId);
}

export function toChannelWebhook(row: WebhookRow, spaceId: string): ChannelWebhook {
  return {
    id: row.id, channelId: row.channelId, name: row.name, avatar: row.avatar, createdAt: row.createdAt,
    active: webhookIssuerAllowed(row, spaceId),
  };
}

/**
 * The avatar files the webhooks of `channelIds`, and the messages they sent
 * there, name. Read before those channels are deleted: the rows go with them.
 */
export function webhookAvatarFiles(channelIds: string[]): string[] {
  if (channelIds.length === 0) return [];
  const db = getDb();
  const rows = [
    ...db.select({ avatar: schema.webhooks.avatar }).from(schema.webhooks)
      .where(inArray(schema.webhooks.channelId, channelIds)).all(),
    ...db.selectDistinct({ avatar: schema.webhookMessages.avatar }).from(schema.webhookMessages)
      .innerJoin(schema.messages, eq(schema.webhookMessages.messageId, schema.messages.id))
      .where(inArray(schema.messages.channelId, channelIds)).all(),
  ];
  return rows.flatMap(({ avatar }) => (avatar && !/^https?:/.test(avatar) ? [avatar] : []));
}
