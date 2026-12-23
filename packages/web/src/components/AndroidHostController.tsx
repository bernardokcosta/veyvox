import { useEffect, useRef, useSyncExternalStore } from 'react';
import { useTranslation } from 'react-i18next';
import i18n from '../i18n';
import {
  clearAllAndroidAlerts,
  clearAndroidAlerts,
  clearAndroidRing,
  getAndroidHost,
  onAndroidCallAction,
  onAndroidMediaDenied,
  openAndroidSettings,
  reportAndroidCall,
  setAndroidLabels,
  subscribeAndroidHost,
} from '../platform/androidHost';
import { useActiveDmCall } from '../hooks/useActiveDmCall';
import { useAuthStore } from '../stores/authStore';
import { useChatStore } from '../stores/chatStore';
import { useSpaceStore } from '../stores/spaceStore';
import { useUIStore } from '../stores/uiStore';
import { useVoiceStore } from '../stores/voiceStore';
import { formatDmHeaderName } from '../utils/dmFormatters';
import { declineIncomingDmCall } from '../utils/dmCall';
import { isChannelOnScreen } from '../utils/windowAttention';
import {
  acceptIncomingDmCall,
  cancelOutgoingDmCall,
  getSpaceEnforcementState,
  handleCameraAction,
  handleDisconnectAction,
  toggleMuteFromControl,
} from '../utils/voiceActions';

/**
 * Headless bridge between the stores and the Android shell. Renders nothing,
 * and runs nothing outside an APK that offers the port. The page stays the one
 * authority over the call: the shell shows what is reported here and asks for
 * changes through the same actions the call controls use.
 */
export function AndroidHostController() {
  const host = useSyncExternalStore(subscribeAndroidHost, getAndroidHost);
  return host ? <ConnectedAndroidHost /> : null;
}

function ConnectedAndroidHost() {
  useAndroidLabels();
  useAndroidCall();
  useCameraOffInBackground();
  useAlertCleanup();
  useMediaDeniedHint();
  return null;
}

function useAndroidLabels(): void {
  const { t, i18n: { language } } = useTranslation(['mobile', 'voice', 'common']);
  useEffect(() => {
    setAndroidLabels({
      channelDm: t('mobile:android.channels.dm'),
      channelMention: t('mobile:android.channels.mention'),
      channelChannel: t('mobile:android.channels.channel'),
      channelIncomingCall: t('mobile:android.channels.incomingCall'),
      newMessage: t('mobile:android.newMessage'),
      accept: t('common:actions.accept'),
      decline: t('common:actions.decline'),
      channelCall: t('mobile:android.channels.call'),
      mute: t('voice:controls.mute'),
      unmute: t('voice:controls.unmute'),
      leave: t('voice:controls.disconnect'),
    });
  }, [t, language]);
}

/**
 * Report the call from the moment it is placed or joined until it ends,
 * through reconnects. A call kept only so the user can retry it is over:
 * nothing is live, and the shell must not hold the microphone for it.
 */
function useAndroidCall(): void {
  const { t } = useTranslation('voice');
  const channelId = useVoiceStore((s) => s.currentVoiceChannelId);
  const outgoingDmId = useVoiceStore((s) => s.outgoingCall?.dmChannelId ?? null);
  const { dmChannelId, title: dmTitle } = useActiveDmCall();
  const status = useVoiceStore((s) => s.voiceConnectionStatus);
  const dropped = useVoiceStore((s) => s.voiceConnectionStatus === 'disconnected' && !!s.connectionError);
  const selfMuted = useVoiceStore((s) => s.isMuted);
  // Read in full by getSpaceEnforcementState; subscribed to here so a
  // moderator's mute reaches the notification.
  const enforced = useVoiceStore(() => {
    const { isSpaceMuted, isSpaceDeafened } = getSpaceEnforcementState();
    return isSpaceMuted || isSpaceDeafened;
  });
  const outgoingTitle = useSpaceStore((s) => {
    const dm = outgoingDmId ? s.dmChannels.find((row) => row.id === outgoingDmId) : undefined;
    return dm ? formatDmHeaderName(dm, useAuthStore.getState().user?.id ?? null) : null;
  });
  // Only the open space lists its channels, so the name is kept from the join.
  const listedName = useSpaceStore((s) => (channelId ? s.channels.find((row) => row.id === channelId)?.name : undefined));
  const joined = useRef<{ id: string; name: string } | null>(null);
  if (channelId && listedName) joined.current = { id: channelId, name: listedName };

  const active = !dropped && !!(channelId || dmChannelId || outgoingDmId);
  const title = channelId
    ? (joined.current?.id === channelId ? joined.current.name : t('status.voiceCall'))
    : dmTitle ?? outgoingTitle ?? t('status.dmCall');
  const text = status === 'connected' ? t('status.connected')
    : status === 'reconnecting' ? t('status.reconnecting') : t('status.connecting');
  const muted = selfMuted || enforced;

  useEffect(() => {
    reportAndroidCall(active ? { title, text, muted, canToggleMute: !enforced } : null);
  }, [active, title, text, muted, enforced]);
  // The layout is gone (logout): no page is left to answer the notification.
  useEffect(() => () => reportAndroidCall(null), []);

  useEffect(() => onAndroidCallAction((action, ringingId) => {
    const voice = useVoiceStore.getState();
    if (action === 'accept' || action === 'decline') {
      // The button may be older than the ring: it answers its own call or none.
      if (!ringingId || voice.incomingCall?.dmChannelId !== ringingId) return;
      if (action === 'accept') acceptIncomingDmCall();
      else declineIncomingDmCall();
    } else if (action === 'leave') {
      if (voice.activeDmCall || voice.currentVoiceChannelId) handleDisconnectAction();
      else if (voice.outgoingCall) cancelOutgoingDmCall(voice.outgoingCall.dmChannelId);
    } else if (voice.isMuted !== (action === 'mute')) {
      toggleMuteFromControl();
    }
  }), []);
}

/**
 * Android stops the camera of an app that is not on screen, which would leave
 * the others with a frozen picture. Turn it off instead, and leave turning it
 * on again to the user.
 */
function useCameraOffInBackground(): void {
  useEffect(() => {
    let turnedOff = false;
    const onVisibility = () => {
      const { isCameraOn, isLiveKitConnected } = useVoiceStore.getState();
      if (document.visibilityState === 'hidden') {
        if (!isCameraOn) return;
        turnedOff = true;
        void handleCameraAction();
      } else if (turnedOff) {
        turnedOff = false;
        if (!isLiveKitConnected) return;
        useUIStore.getState().addToast(i18n.t('mobile:android.cameraPaused'), 'info', 8000, {
          label: i18n.t('voice:controls.cameraOn'),
          onClick: () => { if (!useVoiceStore.getState().isCameraOn) void handleCameraAction(); },
        });
      }
    };
    document.addEventListener('visibilitychange', onVisibility);
    return () => document.removeEventListener('visibilitychange', onVisibility);
  }, []);
}

/** Withdraw notifications the user no longer needs: read here or elsewhere, a ring that ended, a sign-out. */
function useAlertCleanup(): void {
  useEffect(() => {
    // The open conversation never turns unread, and the message list
    // acknowledges it even in the background: it counts once it is on screen.
    const clearSeen = (wasUnread: ReadonlySet<string> | null) => {
      const { currentChannelId, unreadChannels } = useChatStore.getState();
      clearAndroidAlerts((id) => (id === currentChannelId || isChannelOnScreen(id)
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
      if (previous.incomingCall && state.incomingCall?.dmChannelId !== previous.incomingCall.dmChannelId) clearAndroidRing();
    });
    const stopAuth = useAuthStore.subscribe((state, previous) => {
      if (previous.user && state.user?.id !== previous.user.id) clearAllAndroidAlerts();
    });
    return () => {
      stopChat();
      stopVoice();
      stopAuth();
      document.removeEventListener('visibilitychange', onVisibility);
    };
  }, []);
}

const DENIED_HINT_GAP_MS = 10_000;

/**
 * A capture request the user did not get to answer looks like nothing
 * happened. A refusal the user just gave needs no words.
 */
function useMediaDeniedHint(): void {
  useEffect(() => {
    let last = 0;
    return onAndroidMediaDenied((reason) => {
      const blocked = reason === 'system_blocked';
      if ((!blocked && reason !== 'busy') || Date.now() - last < DENIED_HINT_GAP_MS) return;
      last = Date.now();
      useUIStore.getState().addToast(
        i18n.t(blocked ? 'mobile:android.deniedBlocked' : 'mobile:android.deniedBusy'),
        'warning', 8000,
        blocked ? { label: i18n.t('mobile:android.openSettings'), onClick: openAndroidSettings } : undefined,
      );
    });
  }, []);
}
