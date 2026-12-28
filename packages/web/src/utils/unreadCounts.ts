import type { MessageWithUser } from '@veyvox/shared';
import { mentionReaches } from '@veyvox/shared/src/messageAlerts';
import { getChannelNotificationPolicy } from '../hooks/useNotificationSettings';
import { wsSend } from '../hooks/useWebSocket';
import { useAuthStore } from '../stores/authStore';
import { useChatStore } from '../stores/chatStore';
import { isDmChannel, useSpaceStore } from '../stores/spaceStore';
import { useUnreadCountStore } from '../stores/unreadCountStore';
import { mentionInput } from './alerts';
import { isNewerId } from './messageIds';
import { isPassiveSystemMessage } from './systemMessages';

// The server counts when a session starts and when somebody says how far they
// read (websocket.md, "Unread counts"). What happens in between is counted here,
// by the same rules. What cannot be known here is asked: a deleted message may
// have mentioned the user without this client having seen it.

/** Several changes at once, such as a moderator cleaning up, are one question. */
const ASK_AFTER_MS = 500;

const toAsk = new Set<string>();
let askTimer: ReturnType<typeof setTimeout> | undefined;

/** Counts a message that just arrived, unless it is never unread. */
export function countNewMessage(channelId: string, message: MessageWithUser): void {
  if (message.userId === useAuthStore.getState().user?.id || isPassiveSystemMessage(message)) {
    return;
  }

  const mentions = !isDmChannel(channelId)
    && mentionReaches(mentionInput({ channelId, message }), getChannelNotificationPolicy(channelId));
  useUnreadCountStore.getState().countMessage(channelId, message.id, mentions);
}

/** Asks the server to count again. The answer is a `channel_unread_count`. */
export function recountUnread(channelIds: Iterable<string>): void {
  for (const id of channelIds) {
    toAsk.add(id);
  }
  if (toAsk.size === 0 || askTimer !== undefined) {
    return;
  }

  askTimer = setTimeout(() => {
    askTimer = undefined;
    // Unsent, nothing is lost: a session that goes on asks again, a new one brings the counts.
    if (wsSend({ type: 'unread_count', channelIds: [...toAsk] })) {
      toAsk.clear();
    }
  }, ASK_AFTER_MS);
}

/** Asks what could not be asked while there was no connection. */
export function recountMissed(): void {
  recountUnread([]);
}

/** Forgets the questions: a new session brought every count. */
export function forgetRecounts(): void {
  clearTimeout(askTimer);
  askTimer = undefined;
  toAsk.clear();
}

/** Whether the message comes after what the user read of an unread channel. */
function isUnread(channelId: string, messageId: string): boolean {
  const { unreadChannels, readStates } = useChatStore.getState();
  return unreadChannels.has(channelId) && isNewerId(messageId, readStates.get(channelId));
}

/** A message is gone. If it was unread, it no longer counts. */
export function recountAfterDelete(channelId: string, messageId: string): void {
  if (isUnread(channelId, messageId)) {
    recountUnread([channelId]);
  }
}

/** A new text may mention the user, or not any more. */
export function recountAfterEdit(channelId: string, message: MessageWithUser): void {
  const mayMention = message.content?.includes('@') || (useUnreadCountStore.getState().mentions[channelId] ?? 0) > 0;
  if (mayMention && !isDmChannel(channelId) && isUnread(channelId, message.id)) {
    recountUnread([channelId]);
  }
}

/** Which mentions count changed for a whole space. */
export function recountSpace(spaceId: string): void {
  const { channelToSpaceMap } = useSpaceStore.getState();
  recountUnread([...useChatStore.getState().unreadChannels].filter(id => channelToSpaceMap.get(id) === spaceId));
}
