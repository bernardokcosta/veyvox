import { useEffect } from 'react';
import { useAuthStore } from '../stores/authStore';
import { useChatStore } from '../stores/chatStore';
import { useVoiceStore } from '../stores/voiceStore';
import { isChannelOnScreen } from '../utils/windowAttention';

/** What withdraws the notifications of one platform. Must keep its identity. */
export interface AlertCleaner {
  /** Those of the conversations `seen` accepts. */
  clearMessages: (seen: (channelId: string) => boolean) => void;
  clearRing: () => void;
  clearAll: () => void;
}

/** Withdraw notifications the user no longer needs: read here or elsewhere, a ring that ended, a sign-out. */
export function useAlertCleanup({ clearMessages, clearRing, clearAll }: AlertCleaner): void {
  useEffect(() => {
    // The open conversation never turns unread, and the message list
    // acknowledges it even in the background: it counts once it is on screen.
    const clearSeen = (wasUnread: ReadonlySet<string> | null) => {
      const { currentChannelId, unreadChannels } = useChatStore.getState();
      clearMessages((id) => (id === currentChannelId || isChannelOnScreen(id)
        ? document.visibilityState === 'visible' && isChannelOnScreen(id)
        : (wasUnread === null || wasUnread.has(id)) && !unreadChannels.has(id)));
    };
    // A notification from before this page is compared with the first unread
    // state the server sends; until then nothing is known to be read.
    let hydrated = useChatStore.getState().readStates.size > 0;
    if (hydrated) clearSeen(null);
    const stopChat = useChatStore.subscribe((state, previous) => {
      if (state.unreadChannels === previous.unreadChannels) return;
      clearSeen(hydrated ? previous.unreadChannels : null);
      hydrated = true;
    });
    const onVisibility = () => clearSeen(useChatStore.getState().unreadChannels);
    document.addEventListener('visibilitychange', onVisibility);

    const stopVoice = useVoiceStore.subscribe((state, previous) => {
      if (previous.incomingCall && state.incomingCall?.dmChannelId !== previous.incomingCall.dmChannelId) clearRing();
    });
    const stopAuth = useAuthStore.subscribe((state, previous) => {
      if (previous.user && state.user?.id !== previous.user.id) clearAll();
    });
    return () => {
      stopChat();
      stopVoice();
      stopAuth();
      document.removeEventListener('visibilitychange', onVisibility);
    };
  }, [clearMessages, clearRing, clearAll]);
}
