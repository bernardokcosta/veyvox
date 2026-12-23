import { sql, type SQL } from 'drizzle-orm';
import { dmMessages } from './schema.js';

/**
 * Leaves the "X pinned a message" rows out of a `dm_messages` query. They are
 * passive (dm-system.md, "Pins"): in the timeline, and never unread, a
 * sidebar preview or a search result.
 *
 * The id goes through `CAST(id AS INTEGER)`, written as in
 * idx_dm_messages_channel_unread, because that is what the index holds: with
 * the bare column a count would read the row of every unread message. Ids are
 * decimal snowflakes, so the round trip gives the same text.
 */
export function notDmPinNotice(): SQL {
  return sql`NOT EXISTS (SELECT 1 FROM dm_pin_notices WHERE dm_pin_notices.message_id = CAST(CAST(${dmMessages.id} AS INTEGER) AS TEXT))`;
}
