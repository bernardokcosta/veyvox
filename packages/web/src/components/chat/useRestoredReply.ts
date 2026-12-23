import { useEffect } from 'react';
import type { MessageWithUser } from '@veyvox/shared';
import { api, HttpError } from '../../api/client';
import { useChatStore } from '../../stores/chatStore';
import { useComposerStore } from '../../stores/composerStore';
import { isDmChannel } from '../../stores/spaceStore';

/** The message, from the loaded history or the server. Null when it no longer exists or can no longer be read. */
async function findReplyTarget(channelId: string, messageId: string): Promise<MessageWithUser | null> {
  const loaded = useChatStore.getState().messages.get(channelId)?.find((message) => message.id === messageId);
  if (loaded) return loaded;
  try {
    const around = isDmChannel(channelId)
      ? await api.dm.messagesAround(channelId, messageId, 1)
      : await api.channels.messagesAround(channelId, messageId, 1);
    return (around as MessageWithUser[]).find((message) => message.id === messageId) ?? null;
  } catch (error) {
    if (error instanceof HttpError && (error.status === 404 || error.status === 403)) return null;
    throw error;
  }
}

/**
 * Give the composer back the reply it was writing before a reload. The live
 * target (`chatStore.replyTargets`) is in memory only; the composer's saved
 * state keeps the message's id, so the message is looked up once the channel's
 * history has loaded. A target that is gone is forgotten, a network failure
 * leaves it for the next visit, and a reply started or cancelled meanwhile wins.
 */
export function useRestoredReply(channelId: string): void {
  const savedId = useComposerStore((s) => s.get(channelId).replyTo?.id ?? null);
  const hasLiveReply = useChatStore((s) => s.replyTargets.has(channelId));
  const historyLoaded = useChatStore((s) => s.hasMore.has(channelId));

  useEffect(() => {
    // Read now, not from the render: cancelling a reply clears the saved one
    // in an effect of the same commit.
    const stillSaved = () => savedId !== null
      && useComposerStore.getState().get(channelId).replyTo?.id === savedId
      && !useChatStore.getState().replyTargets.has(channelId);
    if (hasLiveReply || !historyLoaded || !stillSaved()) return;
    let cancelled = false;
    void findReplyTarget(channelId, savedId!).then((message) => {
      if (cancelled || !stillSaved()) return;
      if (message) useChatStore.getState().setReplyTo(channelId, message);
      else useComposerStore.getState().setReplyTo(channelId, null);
    }).catch(() => { /* Offline: the saved reply stays for the next visit. */ });
    return () => { cancelled = true; };
  }, [channelId, savedId, hasLiveReply, historyLoaded]);
}
