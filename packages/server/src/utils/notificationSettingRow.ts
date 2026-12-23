import { isNotificationLevel, type NotificationSetting } from '@veyvox/shared';
import type { schema } from '../db/index.js';

/** A stored notification setting as the client and the alert rule read it. */
export function rowToNotificationSetting(row: typeof schema.notificationSettings.$inferSelect): NotificationSetting {
  return {
    suppressEveryone: row.suppressEveryone === 1,
    suppressRoles: row.suppressRoles === 1,
    spaceId: row.spaceId,
    channelId: row.channelId ?? null,
    level: isNotificationLevel(row.level) ? row.level : null,
    muted: row.muted === 1,
    mutedUntil: row.muted === 1 ? row.mutedUntil ?? null : null,
    updatedAt: row.updatedAt,
  };
}
