import { useEffect, useRef } from 'react';
import type { GameCapabilities, GameFocusReason, GameRoomFeatures, GameVisibilityReason } from '@veyvox/shared/src/games';
import { api, HttpError } from '../../api/client';
import { GameChannel } from '../../games/channel/GameChannel';
import type { NoAdmission, People } from '../../games/channel/session';
import { holdShareBack } from '../../utils/shareUplink';
import type { Admission } from '../../games/channel/transport';
import i18n from '../../i18n';
import { useAuthStore } from '../../stores/authStore';
import { useGameStore } from '../../stores/gameStore';
import { useKeybindStore } from '../../stores/keybindStore';
import { useScreenShareSetupStore } from '../../stores/screenShareSetupStore';
import { useSoundboardStore } from '../../stores/soundboardStore';
import { useUIStore } from '../../stores/uiStore';
import { useVoiceStore } from '../../stores/voiceStore';
import { gameKeysNeedRelay, relayGameKey, releaseGameKeys } from '../../utils/gameKeys';
import { keyCodeHash } from '../../utils/keyCode';
import { userDisplayName } from '../../utils/identity';
import { getSfxVolume } from '../../utils/sfx';
import { VeyvoxGameBridge } from './VeyvoxGameBridge';
import { isTyping, keepGameFocus } from './gameFocusKeeper';
import { useGamePresentationStore } from './gamePresentation';

/** How soon a held key is let go after the game loses the keyboard without the window noticing. */
const KEY_OWNER_CHECK_MS = 200;

export interface GameIframeHostProps {
  gameId: string;
  version: string;
  roomId: string;
  channelId: string;
  spaceId: string;
  capabilities?: GameCapabilities;
  /** What the version of the game in this room may use. */
  roomFeatures?: GameRoomFeatures;
  title?: string;
  className?: string;
  onLeaveRoom?: () => void;
  onMinimize?: () => void;
}

function isInCall(channelId: string): boolean {
  const voice = useVoiceStore.getState();
  return voice.isCallConnected && voice.currentVoiceChannelId === channelId;
}

/** The names and pictures of who is in the call. */
function peopleInCall(): People {
  const people: People = {};
  for (const { userId, username, cachedUser } of useVoiceStore.getState().participants) {
    people[userId] = {
      displayName: cachedUser ? userDisplayName(cachedUser) : username,
      avatarUrl: cachedUser?.avatar ?? null,
    };
  }
  return people;
}

async function admit(channelId: string, gameId: string, roomId: string): Promise<Admission | NoAdmission> {
  try {
    return await api.games.enterRoom(channelId, gameId, roomId);
  } catch (error) {
    // Anything else passes: the call is not ready yet, or the server starts again.
    return error instanceof HttpError && error.code === 'forbidden' ? 'not_permitted' : 'later';
  }
}

function isUserDeafened(spaceId: string, userId: string): boolean {
  const voice = useVoiceStore.getState();
  return voice.isDeafened || voice.spaceDeafenedUserIds.has(`${spaceId}:${userId}`);
}

/** Whether the game is on screen, and what took it off when it is not. */
function computeVisibility(): GameVisibilityReason {
  const game = useGameStore.getState();
  const ui = useUIStore.getState();
  if (document.visibilityState !== 'visible') return 'page_hidden';
  if (!game.focused) return 'minimized';
  if (game.presentedViews.size === 0) return 'navigated';
  if (ui.isMobile && ui.mobileStack.at(-1)?.screen !== 'voice-full') return 'navigated';
  return 'shown';
}

/**
 * Something of Veyvox's own is in front of the game. A call that rings is not:
 * its card leaves the game free (`IncomingCallModal`), so a match goes on.
 */
function isCovered(): boolean {
  const ui = useUIStore.getState();
  return !!ui.activeModal
    || useSoundboardStore.getState().open
    || useScreenShareSetupStore.getState().isOpen
    || ui.voiceChatOpen;
}

/** What stands between the game and the player's input, or null when nothing does. */
function computeFocusObstacle(
  channelId: string,
  spaceId: string,
  userId: string,
  windowFocused: boolean,
): GameFocusReason | null {
  const { target, connected } = useGameStore.getState();
  const voice = useVoiceStore.getState();
  const isTarget = !!target
    && target.userId === userId
    && target.channelId === channelId
    && target.spaceId === spaceId
    && target.origin === window.location.origin;
  if (!isTarget || computeVisibility() !== 'shown') return 'hidden';
  if (!windowFocused) return 'window';
  if (isCovered()) return 'covered';
  if (!connected
    || !voice.isCallConnected
    || voice.voiceConnectionStatus !== 'connected'
    || voice.currentVoiceChannelId !== channelId) return 'reconnecting';
  return isUserDeafened(spaceId, userId) ? 'deafened' : null;
}

/**
 * Hosts a sandboxed game plugin iframe and wires `VeyvoxGameBridge` to live
 * Veyvox stores, focus/visibility rules, the keyboard, the connection of the match,
 * i18n, and AudioManager. The sandbox never gets `allow-same-origin`: the game
 * is served from Veyvox's own origin and would reach the account.
 */
export function GameIframeHost({
  gameId,
  version,
  roomId,
  channelId,
  spaceId,
  capabilities,
  roomFeatures,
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

  // The list of games can arrive after the game opened. Read when the game says
  // it is ready: a new bridge would end the data channel of the running match.
  const capabilitiesRef = useRef(capabilities);
  capabilitiesRef.current = capabilities;

  const isRealtime = roomFeatures?.realtime === 1;
  const isDirect = roomFeatures?.realtimeDirect === 1;
  const isSimulated = roomFeatures?.realtimeSimulation === 1;

  useEffect(() => {
    const iframe = iframeRef.current;
    const authUser = useAuthStore.getState().user;
    if (!iframe || !authUser) return;

    const userId = authUser.id;
    let windowFocused = document.hasFocus();
    const reducedMotion =
      typeof window.matchMedia === 'function' &&
      window.matchMedia('(prefers-reduced-motion: reduce)').matches;

    let lastObstacle = computeFocusObstacle(channelId, spaceId, userId, windowFocused);
    let lastDeafened = isUserDeafened(spaceId, userId);
    let lastSfxVolume = getSfxVolume();
    let lastInvalidatedSeq = useGameStore.getState().invalidatedSeq;
    let lastVisibility = computeVisibility();
    let lastPlayable = false;
    /** The game said which keys it uses, so it knows how to pass shortcuts on. */
    let relaysKeys = false;
    let warnedAboutKeys = false;
    const heldKeys = new Set<string>();
    let keyOwnerTimer: number | null = null;

    const ownsKeyboard = () => document.activeElement === iframe && document.hasFocus();
    const releaseKeys = () => {
      if (keyOwnerTimer !== null) window.clearInterval(keyOwnerTimer);
      keyOwnerTimer = null;
      if (heldKeys.size === 0) return;
      heldKeys.clear();
      releaseGameKeys();
    };
    const releaseLostKeys = () => {
      if (!ownsKeyboard()) releaseKeys();
    };
    const onKeyEvent = (code: string, down: boolean) => {
      if (!down) {
        heldKeys.delete(code);
        relayGameKey(code, false);
        if (heldKeys.size === 0) releaseKeys();
        return;
      }
      if (!ownsKeyboard() || !gameKeysNeedRelay()) return;
      heldKeys.add(code);
      // Focus can leave the iframe for another part of the page without any event here.
      keyOwnerTimer ??= window.setInterval(releaseLostKeys, KEY_OWNER_CHECK_MS);
      relayGameKey(code, true);
    };

    /** `afresh`: a page that replaced another has no keyboard, though the iframe still counts as focused. */
    const focusGame = (afresh = false) => {
      if (!lastPlayable || !document.hasFocus() || isTyping()) return;
      // A game that does not pass shortcuts on would take push-to-talk away.
      if (gameKeysNeedRelay() && !relaysKeys) return;
      if (afresh && document.activeElement === iframe) iframe.blur();
      iframe.focus({ preventScroll: true });
    };
    const focusKeeper = keepGameFocus({
      iframe,
      isPlayable: () => lastPlayable && document.hasFocus(),
      focusGame,
    });
    const onKeys = (codes: string[]) => {
      relaysKeys = true;
      focusGame();
      const talk = useKeybindStore.getState().keybinds.find((keybind) => keybind.actionId === 'pushToTalk');
      const used = new Set(codes.map(keyCodeHash));
      if (warnedAboutKeys || !talk || talk.keys.length === 0 || !talk.keys.every((key) => used.has(key))) return;
      warnedAboutKeys = true;
      useUIStore.getState().addToast(i18n.t('voice:games.pushToTalkConflict', { key: talk.displayLabel }), 'info');
    };

    let channel: GameChannel | null = null;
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
      focused: lastObstacle === null,
      focusReason: lastObstacle ?? undefined,
      visible: lastVisibility === 'shown',
      roomFeatures: {
        ...(isRealtime && { realtime: 1 }),
        ...(isDirect && { realtimeDirect: 1 }),
        ...(isSimulated && { realtimeSimulation: 1 }),
      },
      createRealtime: (post) => {
        channel = new GameChannel({
          selfId: userId,
          isPermitted: isRealtime,
          isDirectPermitted: isDirect,
          post,
          isInCall: () => isInCall(channelId),
          admit: () => admit(channelId, gameId, roomId),
          people: peopleInCall,
          holdShareBack,
        });
        return channel;
      },
      onReady: () => {
        relaysKeys = false;
        releaseKeys();
        useGamePresentationStore.getState().request(null);
        focusGame(true);
      },
      onKeys,
      onKeyEvent,
      onPresentation: (presentation) => {
        useGamePresentationStore.getState().request(presentation);
        // Answered also when nothing changes; what takes longer follows on its own.
        window.setTimeout(() => bridge.updatePresentation(useGamePresentationStore.getState().applied), 0);
      },
      getCapabilities: () => capabilitiesRef.current ?? {},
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
      const nextObstacle = computeFocusObstacle(channelId, spaceId, userId, windowFocused);
      if (nextObstacle !== lastObstacle) {
        lastObstacle = nextObstacle;
        bridge.updateFocus(nextObstacle);
      }

      const nextVisibility = computeVisibility();
      if (nextVisibility !== lastVisibility) {
        // From one hidden state to another the game has nothing to do.
        const changed = (nextVisibility === 'shown') !== (lastVisibility === 'shown');
        lastVisibility = nextVisibility;
        if (changed) bridge.updateVisibility(nextVisibility === 'shown', nextVisibility);
      }
      const nextPlayable = nextVisibility === 'shown' && !isCovered() && windowFocused;
      if (nextPlayable !== lastPlayable) {
        lastPlayable = nextPlayable;
        if (nextPlayable) {
          focusGame();
          // What closes gives the focus to the button that opened it, after this.
          focusKeeper.returnFocus();
        }
        // Off screen it must not go on receiving what the user types.
        else if (nextVisibility !== 'shown' && document.activeElement === iframe) iframe.blur();
      }
      releaseLostKeys();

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
      useGamePresentationStore.subscribe((now, before) => {
        if (now.applied !== before.applied) bridge.updatePresentation(now.applied);
      }),
      useGameStore.subscribe(sync),
      useVoiceStore.subscribe((now, before) => {
        if (now.participants !== before.participants) channel?.updatePeople();
        sync();
      }),
      useUIStore.subscribe(sync),
      useSoundboardStore.subscribe(sync),
      useScreenShareSetupStore.subscribe(sync),
    ];

    window.addEventListener('blur', onBlur);
    window.addEventListener('focus', onFocus);
    document.addEventListener('focusin', onFocusIn);
    document.addEventListener('visibilitychange', sync);
    i18n.on('languageChanged', onLanguageChanged);
    sync();

    return () => {
      clearBlurCheck();
      focusKeeper.stop();
      releaseKeys();
      useGamePresentationStore.getState().request(null);
      unsubscribers.forEach((unsub) => unsub());
      window.removeEventListener('blur', onBlur);
      window.removeEventListener('focus', onFocus);
      document.removeEventListener('focusin', onFocusIn);
      document.removeEventListener('visibilitychange', sync);
      i18n.off('languageChanged', onLanguageChanged);
      bridge.dispose();
    };
  }, [gameId, version, roomId, channelId, spaceId, isRealtime, isDirect, isSimulated]);

  const src = `/api/games/${encodeURIComponent(gameId)}/v/${encodeURIComponent(version)}/assets/index.html?r=${encodeURIComponent(roomId)}`;

  return (
    <iframe
      ref={iframeRef}
      sandbox="allow-scripts allow-pointer-lock"
      allow="fullscreen; gamepad; autoplay"
      src={src}
      title={title ?? gameId}
      className={className ?? 'w-full h-full border-0'}
    />
  );
}
