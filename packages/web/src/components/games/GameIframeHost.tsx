import { useEffect, useRef } from 'react';
import type { GameCapabilities } from '@veyvox/shared/src/games';
import i18n from '../../i18n';
import { useAuthStore } from '../../stores/authStore';
import { useGameStore } from '../../stores/gameStore';
import { useScreenShareSetupStore } from '../../stores/screenShareSetupStore';
import { useSoundboardStore } from '../../stores/soundboardStore';
import { useUIStore } from '../../stores/uiStore';
import { useVoiceStore } from '../../stores/voiceStore';
import { getSfxVolume } from '../../utils/sfx';
import { VeyvoxGameBridge } from './VeyvoxGameBridge';

export interface GameIframeHostProps {
  gameId: string;
  version: string;
  roomId: string;
  channelId: string;
  spaceId: string;
  capabilities?: GameCapabilities;
  title?: string;
  className?: string;
  onLeaveRoom?: () => void;
  onMinimize?: () => void;
}

function isUserDeafened(spaceId: string, userId: string): boolean {
  const voice = useVoiceStore.getState();
  return voice.isDeafened || voice.spaceDeafenedUserIds.has(`${spaceId}:${userId}`);
}

function computeEffectiveFocus(
  channelId: string,
  spaceId: string,
  userId: string,
  windowFocused: boolean,
): boolean {
  const game = useGameStore.getState();
  const ui = useUIStore.getState();
  const voice = useVoiceStore.getState();
  const target = game.target;
  return (
    !!target &&
    target.userId === userId &&
    target.channelId === channelId &&
    target.spaceId === spaceId &&
    target.origin === window.location.origin &&
    game.connected &&
    game.focused &&
    game.presentedViews.size > 0 &&
    voice.isLiveKitConnected &&
    voice.voiceConnectionStatus === 'connected' &&
    voice.currentVoiceChannelId === channelId &&
    !isUserDeafened(spaceId, userId) &&
    !ui.activeModal &&
    !useSoundboardStore.getState().open &&
    !useScreenShareSetupStore.getState().isOpen &&
    !voice.incomingCall &&
    (!ui.isMobile || ui.mobileStack.at(-1)?.screen === 'voice-full') &&
    !ui.voiceChatOpen &&
    document.visibilityState === 'visible' &&
    windowFocused
  );
}

/**
 * Hosts a sandboxed game plugin iframe (`sandbox="allow-scripts"`) and wires
 * `VeyvoxGameBridge` to live Veyvox stores, focus/visibility rules, i18n, and AudioManager.
 */
export function GameIframeHost({
  gameId,
  version,
  roomId,
  channelId,
  spaceId,
  capabilities,
  title,
  className,
  onLeaveRoom,
  onMinimize,
}: GameIframeHostProps) {
  const iframeRef = useRef<HTMLIFrameElement | null>(null);
  const onLeaveRoomRef = useRef(onLeaveRoom);
  const onMinimizeRef = useRef(onMinimize);
  onLeaveRoomRef.current = onLeaveRoom;
  onMinimizeRef.current = onMinimize;

  const capRanking = capabilities?.ranking;
  const capBots = capabilities?.bots;

  useEffect(() => {
    const iframe = iframeRef.current;
    const authUser = useAuthStore.getState().user;
    if (!iframe || !authUser) return;

    const userId = authUser.id;
    let windowFocused = document.hasFocus();
    const reducedMotion =
      typeof window.matchMedia === 'function' &&
      window.matchMedia('(prefers-reduced-motion: reduce)').matches;

    let lastFocused = computeEffectiveFocus(channelId, spaceId, userId, windowFocused);
    let lastDeafened = isUserDeafened(spaceId, userId);
    let lastSfxVolume = getSfxVolume();
    let lastInvalidatedSeq = useGameStore.getState().invalidatedSeq;

    const bridge = new VeyvoxGameBridge({
      iframe,
      gameId,
      version,
      roomId,
      channelId,
      spaceId,
      user: {
        id: authUser.id,
        username: authUser.username,
        displayName: authUser.displayName ?? authUser.username,
        avatarUrl: authUser.avatar ?? null,
      },
      locale: i18n.resolvedLanguage ?? i18n.language ?? 'en',
      reducedMotion,
      audio: {
        deafened: lastDeafened,
        sfxVolume: lastSfxVolume,
      },
      focused: lastFocused,
      capabilities: {
        ...(capRanking !== undefined ? { ranking: capRanking } : {}),
        ...(capBots !== undefined ? { bots: capBots } : {}),
      },
      onLeaveRoom: () => {
        if (onLeaveRoomRef.current) onLeaveRoomRef.current();
        else {
          useGameStore.getState().leaveRoom();
          void useGameStore.getState().loadChannelRooms(channelId);
        }
      },
      onMinimize: () => {
        if (onMinimizeRef.current) onMinimizeRef.current();
        else useGameStore.getState().setFocused(false);
      },
    });

    const sync = () => {
      const nextFocused = computeEffectiveFocus(channelId, spaceId, userId, windowFocused);
      if (nextFocused !== lastFocused) {
        lastFocused = nextFocused;
        bridge.updateFocus(nextFocused);
      }

      const nextDeafened = isUserDeafened(spaceId, userId);
      const nextSfxVolume = getSfxVolume();
      if (nextDeafened !== lastDeafened || nextSfxVolume !== lastSfxVolume) {
        lastDeafened = nextDeafened;
        lastSfxVolume = nextSfxVolume;
        bridge.updateAudio({ deafened: nextDeafened, sfxVolume: nextSfxVolume });
      }

      const gameState = useGameStore.getState();
      if (gameState.invalidatedSeq !== lastInvalidatedSeq) {
        lastInvalidatedSeq = gameState.invalidatedSeq;
        const inv = gameState.lastInvalidated;
        if (inv && inv.channelId === channelId && inv.gameId === gameId && inv.roomId === roomId) {
          bridge.notifyWsInvalidated(inv.channelId, inv.gameId, inv.roomId);
        }
      }
    };

    let blurCheckTimer: number | null = null;
    const clearBlurCheck = () => {
      if (blurCheckTimer !== null) {
        window.clearTimeout(blurCheckTimer);
        blurCheckTimer = null;
      }
    };
    const syncWindowFocus = () => {
      windowFocused = document.hasFocus();
      sync();
    };

    const onBlur = () => {
      // Clicking inside the sandboxed game iframe fires `blur` on the parent
      // window while the top-level document still owns focus (`document.hasFocus()`
      // stays true). Checking `document.hasFocus()` keeps focus active on iframe
      // clicks while still pausing when the OS window actually loses focus.
      syncWindowFocus();
      clearBlurCheck();
      blurCheckTimer = window.setTimeout(() => {
        blurCheckTimer = null;
        syncWindowFocus();
      }, 0);
    };
    const onFocus = () => {
      clearBlurCheck();
      windowFocused = true;
      sync();
    };
    const onFocusIn = () => {
      clearBlurCheck();
      syncWindowFocus();
    };
    const onLanguageChanged = (lng: string) => {
      bridge.updateLocale(lng);
    };

    const unsubscribers = [
      useGameStore.subscribe(sync),
      useVoiceStore.subscribe(sync),
      useUIStore.subscribe(sync),
      useSoundboardStore.subscribe(sync),
      useScreenShareSetupStore.subscribe(sync),
    ];

    window.addEventListener('blur', onBlur);
    window.addEventListener('focus', onFocus);
    document.addEventListener('focusin', onFocusIn);
    document.addEventListener('visibilitychange', sync);
    i18n.on('languageChanged', onLanguageChanged);

    return () => {
      clearBlurCheck();
      unsubscribers.forEach((unsub) => unsub());
      window.removeEventListener('blur', onBlur);
      window.removeEventListener('focus', onFocus);
      document.removeEventListener('focusin', onFocusIn);
      document.removeEventListener('visibilitychange', sync);
      i18n.off('languageChanged', onLanguageChanged);
      bridge.dispose();
    };
  }, [gameId, version, roomId, channelId, spaceId, capRanking, capBots]);

  const src = `/api/games/${encodeURIComponent(gameId)}/v/${encodeURIComponent(version)}/assets/index.html?r=${encodeURIComponent(roomId)}`;

  return (
    <iframe
      ref={iframeRef}
      sandbox="allow-scripts"
      src={src}
      title={title ?? gameId}
      className={className ?? 'w-full h-full border-0'}
    />
  );
}
