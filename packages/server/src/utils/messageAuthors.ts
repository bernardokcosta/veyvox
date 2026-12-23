import { inArray } from 'drizzle-orm';
import type { MessageWithUser, User } from '@veyvox/shared';
import { webhookAuthorId } from '@veyvox/shared/src/constants.js';
import { getDb, schema } from '../db/index.js';
import { sanitizeUser } from './sanitize.js';

type MessageRow = typeof schema.messages.$inferSelect;
type UserRow = typeof schema.users.$inferSelect;
type WebhookMessageRow = typeof schema.webhookMessages.$inferSelect;

/** Who a channel message shows as its author, and what comes with a webhook's. */
export interface MessageAuthor {
  /** The fields that name the author on the wire. */
  identity: Pick<MessageWithUser, 'userId' | 'user' | 'webhookId' | 'webhookName'>;
  /** The delivery row of a webhook's message; null for a member's. */
  webhook: WebhookMessageRow | null;
}

export function accountAuthor(row: UserRow): MessageAuthor {
  return { identity: { userId: row.id, user: sanitizeUser(row) }, webhook: null };
}

/**
 * A webhook has no account. Its messages carry a user object built from the
 * delivery row, so clients draw a name and an avatar as for any author; the id
 * is not an account's (`webhookAuthorId`).
 */
function webhookAuthor(row: WebhookMessageRow, createdAt: number): MessageAuthor {
  const id = webhookAuthorId(row.webhookId);
  const user: User = {
    id, username: 'webhook', displayName: row.name, avatar: row.avatar,
    banner: null, accentColor: null, avatarColor: null, bio: null, status: 'offline', customStatus: null,
    isAdmin: false, isBot: false, discoverable: false, profileUpdatedAt: 0, createdAt,
  };
  return { identity: { userId: id, user, webhookId: row.webhookId, webhookName: row.webhookName }, webhook: row };
}

/**
 * The authors of channel message rows, keyed by message id, with one query for
 * the accounts and one for the webhooks. A message whose author row is gone
 * has no entry.
 */
export function loadMessageAuthors(rows: MessageRow[]): Map<string, MessageAuthor> {
  const db = getDb();
  const userIds = [...new Set(rows.flatMap((m) => (m.userId === null ? [] : [m.userId])))];
  const users = new Map(
    (userIds.length > 0 ? db.select().from(schema.users).where(inArray(schema.users.id, userIds)).all() : [])
      .map((row) => [row.id, accountAuthor(row)]),
  );
  const webhookMessageIds = rows.flatMap((m) => (m.userId === null ? [m.id] : []));
  const webhooks = new Map(
    (webhookMessageIds.length > 0
      ? db.select().from(schema.webhookMessages).where(inArray(schema.webhookMessages.messageId, webhookMessageIds)).all()
      : []).map((row) => [row.messageId, row]),
  );
  const authors = new Map<string, MessageAuthor>();
  for (const message of rows) {
    const webhook = webhooks.get(message.id);
    const author = message.userId !== null ? users.get(message.userId) : webhook && webhookAuthor(webhook, message.createdAt);
    if (author) authors.set(message.id, author);
  }
  return authors;
}
