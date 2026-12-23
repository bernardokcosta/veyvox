import { and, eq, lt } from 'drizzle-orm';
import { MESSAGE_CLIENT_ID_PATTERN } from '@veyvox/shared';
import { getDb, schema } from '../db/index.js';

/**
 * Idempotent message creation (docs/systems/api.md, "Repeating a send").
 *
 * A client may name a send with a `clientId` of its own. The first request
 * stores the message and the key together; a repeat of it, sent because the
 * answer never arrived, gets the stored message back instead of a second one.
 * A send without a key is unaffected.
 */

/** How long a repeat is recognised. Clients give up on a queued send before this. */
export const SEND_KEY_RETENTION_MS = 7 * 24 * 60 * 60 * 1000;

export type SendKeyCheck =
  /** No key, or one not used yet: create the message. */
  | { state: 'new'; clientId: string | null }
  /** The message this key created, which may have been deleted since. */
  | { state: 'sent'; messageId: string }
  /** Not a key, or one already used in another channel. */
  | { state: 'invalid' };

/** What `clientId` means for a send by `userId` into the channel or DM `channelId`. */
export function checkSendKey(userId: string, channelId: string, clientId: unknown): SendKeyCheck {
  if (clientId === undefined || clientId === null) return { state: 'new', clientId: null };
  if (typeof clientId !== 'string' || !MESSAGE_CLIENT_ID_PATTERN.test(clientId)) return { state: 'invalid' };
  const used = getDb().select()
    .from(schema.messageSendKeys)
    .where(and(eq(schema.messageSendKeys.userId, userId), eq(schema.messageSendKeys.clientId, clientId)))
    .get();
  if (!used) return { state: 'new', clientId };
  return used.channelId === channelId ? { state: 'sent', messageId: used.messageId } : { state: 'invalid' };
}

/** Store the key in the transaction that stores its message. A send without a key stores nothing. */
export function recordSendKey(
  tx: Pick<ReturnType<typeof getDb>, 'insert'>,
  key: { userId: string; clientId: string | null; channelId: string; messageId: string; createdAt: number },
): void {
  const { clientId } = key;
  if (clientId === null) return;
  tx.insert(schema.messageSendKeys).values({ ...key, clientId }).run();
}

/** Drop the keys past their retention. */
export function pruneSendKeys(now: number = Date.now()): number {
  return getDb().delete(schema.messageSendKeys)
    .where(lt(schema.messageSendKeys.createdAt, now - SEND_KEY_RETENTION_MS))
    .run().changes;
}
