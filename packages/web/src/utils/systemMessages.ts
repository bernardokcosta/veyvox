import type { DmMessageWithUser, MessageWithUser } from '@veyvox/shared';
import { parseDmSystemEvent } from '@veyvox/shared/src/dmSystemEvents';

/**
 * True for a system row that is timeline history only: it makes no sound or
 * notification and is never unread. Every system row of a space channel (a
 * poke, a pin notice), and in a DM the pin notice; a DM's other system rows
 * (a call, a member change, an invitation) alert like messages.
 */
export function isPassiveSystemMessage(message: MessageWithUser | DmMessageWithUser): boolean {
  if (message.type !== 'system') return false;
  return !('dmChannelId' in message) || parseDmSystemEvent(message.content)?.event === 'message_pinned';
}
