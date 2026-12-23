import { useEffect, useRef } from 'react';
import { matchPath, useNavigate } from 'react-router-dom';
import { isMobileViewport } from '../platform/interfaceScale';
import { useChatStore, addedRealtimeMessageEvents } from '../stores/chatStore';
import { useVoiceStore } from '../stores/voiceStore';
import { useAuthStore } from '../stores/authStore';
import { onNotificationClick, updateBadgeCount, type AlertOptions } from '../platform/notifications';
import { messageAlertCategory, messageAlertsUser, showAlertNotification } from '../utils/alerts';
import { hasWindowAttention, trackWindowAttention } from '../utils/windowAttention';
import i18n from '../i18n';
import { useSpaceStore } from '../stores/spaceStore';
import { useUIStore } from '../stores/uiStore';
import { openScreenOnCurrentEntry } from '../utils/mobileHistory';
import { useAppBadgeCount } from '../hooks/useAppBadgeCount';
import { isRingingCallLine, notificationBody, notificationTitle } from '../utils/notificationBody';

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
  const waitingClick = useRef<{ click: AlertOptions; at: number } | null>(null);

  useEffect(() => {
    const open = ({ channelId, spaceId, userId, own, kind }: AlertOptions) => {
      if (kind === 'friend_request') {
        navigate('/channels/@me');
        if (useUIStore.getState().isMobile) openScreenOnCurrentEntry('friends', {});
        return;
      }
      if (!channelId || (!own && (!userId || userId !== useAuthStore.getState().user?.id))) return;
      const spaces = useSpaceStore.getState();
      const targetSpace = spaces.channelToSpaceMap.get(channelId);
      if (targetSpace !== spaceId || (!targetSpace && !spaces.dmChannels.some(dm => dm.id === channelId))) return;
      const resolvedSpace = targetSpace || '@me';
      const ui = useUIStore.getState();
      const top = ui.mobileStack.at(-1);
      if (ui.isMobile && top?.screen === 'channel-chat' && top.params?.channelId === channelId) return;
      navigate(`/channels/${targetSpace ? encodeURIComponent(targetSpace) : '@me'}/${encodeURIComponent(channelId)}`);
      if (ui.isMobile) openScreenOnCurrentEntry('channel-chat', { channelId, spaceId: resolvedSpace });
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
    // The worker opened the app for a click (push-sw.js). The address shows the
    // conversation; on a phone that is a screen, opened once it is known.
    const { hash, pathname } = window.location;
    if (hash === '#notification') {
      navigate(pathname, { replace: true });
      const target = matchPath('/channels/:spaceId/:channelId', pathname)?.params;
      if (target?.channelId && isMobileViewport()) {
        waitingClick.current = {
          click: { own: true, channelId: target.channelId, spaceId: target.spaceId === '@me' ? undefined : target.spaceId }, at: Date.now(),
        };
      }
    }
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
        const alert = newEvents.find((event) => messageAlertsUser(event) && !isRingingCallLine(event.message));
        if (alert) {
          const { message } = alert;
          // The event's channel id is the one the message was filed under; a
          // DM message has no `channelId` of its own (it has `dmChannelId`).
          showAlertNotification('message', notificationTitle(message, alert.channelId), notificationBody(message, alert.channelId), {
            messageId: message.id,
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

  const badgeCount = useAppBadgeCount();
  useEffect(() => updateBadgeCount(badgeCount), [badgeCount]);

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
