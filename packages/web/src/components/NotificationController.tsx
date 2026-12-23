import { useEffect, useRef } from 'react';
import { useNavigate } from 'react-router-dom';
import { useChatStore, addedRealtimeMessageEvents } from '../stores/chatStore';
import { useVoiceStore } from '../stores/voiceStore';
import { useAuthStore } from '../stores/authStore';
import { onNotificationClick, updateBadgeCount, type NotificationOptions } from '../platform/notifications';
import { messageAlertCategory, messageAlertsUser, showAlertNotification } from '../utils/alerts';
import { hasWindowAttention, trackWindowAttention } from '../utils/windowAttention';
import i18n from '../i18n';
import { useSpaceStore } from '../stores/spaceStore';
import { useUIStore } from '../stores/uiStore';
import { replaceEmojiShortcodesInMarkdownSource } from '../utils/emojiShortcodes';
import { isStickerMessage } from '../utils/stickerMessages';

/** How long a click made before the client has loaded may still open its conversation. */
const CLICK_WAIT_MS = 30_000;

/**
 * Headless component that bridges store events to native OS notifications and badge counts.
 * Renders nothing — lives alongside SoundController in AppLayout.
 *
 * A message raises a notification only when `messageAlertsUser` says it alerts
 * the user, the same rule as `message.ogg`. Notifications go through
 * `showAlertNotification`, which applies the Do Not Disturb rule; the badge
 * does not, because it is silent (sounds.md). No notification is raised while
 * the window has the user's attention (`hasWindowAttention`).
 */
export function NotificationController() {
  const navigate = useNavigate();
  const currentUser = useAuthStore((s) => s.user);
  const isInitialMount = useRef(true);
  /** A click waiting for the client to load; navigating re-runs the effect below. */
  const waitingClick = useRef<{ click: NotificationOptions; at: number } | null>(null);

  useEffect(() => {
    const open = ({ channelId, spaceId, userId }: NotificationOptions) => {
      if (!channelId || !userId || userId !== useAuthStore.getState().user?.id) return;
      const spaces = useSpaceStore.getState();
      const targetSpace = spaces.channelToSpaceMap.get(channelId);
      if (targetSpace !== spaceId || (!targetSpace && !spaces.dmChannels.some(dm => dm.id === channelId))) return;
      const resolvedSpace = targetSpace || '@me';
      const ui = useUIStore.getState();
      if (ui.isMobile) {
        const top = ui.mobileStack.at(-1);
        if (top?.screen !== 'channel-chat' || top.params?.channelId !== channelId) {
          ui.pushMobileScreen('channel-chat', { channelId, spaceId: resolvedSpace });
        }
      }
      navigate(`/channels/${targetSpace ? encodeURIComponent(targetSpace) : '@me'}/${encodeURIComponent(channelId)}`);
    };
    // A notification can start the app (Android): the account and its
    // conversations arrive after the click, and `open` checks against both.
    const loaded = () => {
      const { channelToSpaceMap, dmChannels } = useSpaceStore.getState();
      return !!useAuthStore.getState().user && (channelToSpaceMap.size > 0 || dmChannels.length > 0);
    };
    const stopWaiting = useSpaceStore.subscribe(() => {
      if (!waitingClick.current || !loaded()) return;
      const { click, at } = waitingClick.current;
      waitingClick.current = null;
      if (Date.now() - at < CLICK_WAIT_MS) open(click);
    });
    const stopClicks = onNotificationClick((click) => {
      if (loaded()) open(click);
      else waitingClick.current = { click, at: Date.now() };
    });
    return () => { stopWaiting(); stopClicks(); };
  }, [navigate]);

  // Window focus and visibility, shared with the message alert rule.
  useEffect(() => trackWindowAttention(), []);

  // Message notifications
  useEffect(() => {
    const timer = setTimeout(() => {
      isInitialMount.current = false;
    }, 1000);

    const unsubscribeChat = useChatStore.subscribe((state, prevState) => {
      if (isInitialMount.current) return;
      if (hasWindowAttention()) return;

      if (state.realtimeMessageEvents !== prevState.realtimeMessageEvents) {
        const newEvents = addedRealtimeMessageEvents(prevState.realtimeMessageEvents, state.realtimeMessageEvents);
        // One notification per batch: the first message that alerts the user.
        const alert = newEvents.find((event) => messageAlertsUser(event));
        if (alert) {
          const { message } = alert;
          // i18n.t, not a hook: read at notification time, in the language
          // selected now rather than when this subscription was made.
          const displayName = message.user?.displayName || message.user?.username || i18n.t('chat:notification.unknownSender');
          const body = isStickerMessage(message.content)
            ? i18n.t('chat:stickers.sticker')
            : message.content
              ? replaceEmojiShortcodesInMarkdownSource(message.content).replace(/[*_~`>#\-\[\]]/g, '').slice(0, 100)
              : i18n.t('chat:notification.attachmentOnly');
          // The event's channel id is the one the message was filed under; a
          // DM message has no `channelId` of its own (it has `dmChannelId`).
          showAlertNotification('message', displayName, body, {
            channelId: alert.channelId,
            spaceId: useSpaceStore.getState().channelToSpaceMap.get(alert.channelId),
            userId: currentUser?.id,
            kind: messageAlertCategory(alert),
          });
        }
      }
    });

    return () => {
      clearTimeout(timer);
      unsubscribeChat();
    };
  }, [currentUser?.id]);

  // Badge count (Electron only)
  useEffect(() => {
    const unsubscribe = useChatStore.subscribe((state) => {
      updateBadgeCount(state.unreadChannels.size);
    });
    return unsubscribe;
  }, []);

  // DM call notification
  useEffect(() => {
    let prevIncoming: { dmChannelId: string | null; callerId: string; callerName: string } | null = null;

    const unsubscribe = useVoiceStore.subscribe((state) => {
      if (state.incomingCall && !prevIncoming && !hasWindowAttention()) {
        showAlertNotification(
          'incoming_call',
          i18n.t('voice:incomingCall.notificationTitle'),
          i18n.t('voice:incomingCall.notificationBody', { name: state.incomingCall.callerName }),
          {
            channelId: state.incomingCall.dmChannelId ?? undefined,
            userId: useAuthStore.getState().user?.id,
            kind: 'incoming_call',
          },
        );
      }
      prevIncoming = state.incomingCall;
    });
    return unsubscribe;
  }, []);

  return null;
}
