import { useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react';
import { createPortal } from 'react-dom';
import { useAuthStore } from '../../stores/authStore';
import { useGameStore } from '../../stores/gameStore';
import { useSpaceStore } from '../../stores/spaceStore';
import { useVoiceStore } from '../../stores/voiceStore';
import { useFullscreenElement, usePortalContainer } from '../../hooks/usePortalContainer';
import { broadcastVoiceStatus } from '../../utils/voice';
import { isVoiceRecovering } from '../../utils/voiceRecovery';
import { GameIframeHost } from './GameIframeHost';
import { GameImmersiveControls } from './GameImmersiveControls';
import { useGamePresentation, useGamePresentationStore } from './gamePresentation';
import { useGameStageAnchor } from './gameStageAnchor';
import { countWork } from '../../utils/gamePerf';

const SAFETY_REFRESH_MS = 30_000;
/** How long a game stays open while the call comes back by itself. */
const RECOVERY_HOLD_MS = 60_000;

/** Chromium 133+: moves an element without reloading the frames inside it. */
type MovableParent = Element & { moveBefore?: (node: Node, child: Node | null) => void };

function moveInto(parent: MovableParent, host: HTMLElement): void {
  if (host.isConnected && parent.moveBefore) {
    try {
      parent.moveBefore(host, null);
      return;
    } catch {
      // Not a move the browser can do in place; the frame reloads instead.
    }
  }
  parent.appendChild(host);
}

/**
 * An element of its own for the iframe, kept where fullscreen shows it.
 * Portaling into the fullscreen element directly would build a new iframe on
 * every switch, and the match would start over.
 */
function useGameHostElement(): HTMLElement {
  const container = usePortalContainer();
  const fullscreen = useFullscreenElement();
  const [host] = useState(() => document.createElement('div'));
  useLayoutEffect(() => {
    // With the game itself in fullscreen, moving it would end that.
    if (host.parentNode === container || host.contains(fullscreen)) return;
    moveInto(container, host);
  }, [container, fullscreen, host]);
  useLayoutEffect(() => () => host.remove(), [host]);
  return host;
}

/**
 * Single app-level lifecycle owner for the generic game plugin platform.
 *
 * - Binds `useGameStore` to the active voice channel + space + authenticated user.
 * - Loads `availableGames` and `channelRooms` and keeps rooms lightly synced (30s
 *   safety timer while visible; WS `game_updated` refreshes immediately).
 * - Mounts ZERO iframes until the user explicitly joins a room (`joinedRoom !== null`).
 * - Once joined, keeps a single persistent `<GameIframeHost>` mounted across minimize
 *   and refocus transitions so the iframe never reloads while SFX alerts remain active
 *   and music pauses automatically when unfocused.
 * - Keeps the iframe through a voice reconnect and an automatic rejoin of the same
 *   channel, for up to a minute, so the match goes on where it was.
 * - Announces entering, changing and leaving a room with the voice status, so everyone
 *   who can see the channel knows who is playing.
 */
export function GameSession() {
  countWork('render GameSession');
  const userId = useAuthStore((s) => s.user?.id);
  const channelId = useVoiceStore((s) => s.currentVoiceChannelId);
  const connected = useVoiceStore(
    (s) => s.isLiveKitConnected && s.voiceConnectionStatus === 'connected',
  );
  const recovering = useVoiceStore(isVoiceRecovering);
  const channel = useSpaceStore((s) =>
    channelId ? s.spaceChannelIndex.get(channelId) : undefined,
  );
  const supported = useGameStore((s) => s.supported);
  const joinedRoom = useGameStore((s) => s.joinedRoom);
  const focused = useGameStore((s) => s.focused);
  const availableGames = useGameStore((s) => s.availableGames);
  const stageMounted = useGameStageAnchor((s) => s.mounted);
  const stageRect = useGameStageAnchor((s) => s.rect);
  const immersive = useGamePresentationStore((s) => s.applied.immersive);
  const hostElement = useGameHostElement();
  const [holdExpired, setHoldExpired] = useState(false);

  useEffect(() => {
    setHoldExpired(false);
    if (connected) return;
    const timer = window.setTimeout(() => setHoldExpired(true), RECOVERY_HOLD_MS);
    return () => window.clearTimeout(timer);
  }, [connected]);

  const target = useMemo(
    () =>
      userId && channelId && channel?.type === 'voice' && supported
        ? {
            userId,
            channelId,
            spaceId: channel.spaceId,
            origin: window.location.origin,
          }
        : null,
    [userId, channelId, channel?.type, channel?.spaceId, supported],
  );

  useEffect(() => {
    const store = useGameStore.getState();
    store.bind(target, connected);
    if (!target || !connected) return;

    void store.loadAvailableGames(target.spaceId);
    void store.loadChannelRooms(target.channelId);

    const visible = () => document.visibilityState === 'visible';
    let timer: number | undefined;

    const arm = () => {
      window.clearTimeout(timer);
      if (!visible()) return;
      timer = window.setTimeout(() => {
        if (!visible()) return;
        void useGameStore.getState().loadChannelRooms(target.channelId);
        arm();
      }, SAFETY_REFRESH_MS);
    };

    const onVisibility = () => {
      if (visible()) {
        void useGameStore.getState().loadChannelRooms(target.channelId);
      }
      arm();
    };

    arm();
    document.addEventListener('visibilitychange', onVisibility);
    return () => {
      window.clearTimeout(timer);
      document.removeEventListener('visibilitychange', onVisibility);
    };
  }, [target, connected]);

  const roomKey = target && joinedRoom
    ? `${target.channelId}:${joinedRoom.gameId}:${joinedRoom.roomId}`
    : null;
  const announcedRoom = useRef<string | null>(null);
  useEffect(() => {
    if (announcedRoom.current === roomKey) return;
    announcedRoom.current = roomKey;
    broadcastVoiceStatus();
  }, [roomKey]);

  const mounted = target !== null && joinedRoom !== null && (connected || (recovering && !holdExpired));
  const isStageVisible = mounted && focused && stageMounted;
  useGamePresentation(isStageVisible);
  useEffect(() => {
    if (!isStageVisible) return;
    // globals.css: nothing over the game blurs what it draws.
    document.documentElement.dataset.gameOnScreen = '';
    return () => { delete document.documentElement.dataset.gameOnScreen; };
  }, [isStageVisible]);

  if (!mounted) return null;

  const gameMeta = availableGames.find((g) => g.id === joinedRoom.gameId);

  const containerStyle: React.CSSProperties =
    isStageVisible && immersive
      ? { position: 'fixed', inset: 0, zIndex: 15 }
      : isStageVisible && stageRect
      ? {
          position: 'fixed',
          top: `${stageRect.top}px`,
          left: `${stageRect.left}px`,
          width: `${stageRect.width}px`,
          height: `${stageRect.height}px`,
          zIndex: 15,
        }
      : {
          position: 'fixed',
          top: 0,
          left: 0,
          width: 0,
          height: 0,
          opacity: 0,
          pointerEvents: 'none',
          overflow: 'hidden',
          zIndex: -1,
        };

  return createPortal(
    <div
      data-testid="game-iframe-container"
      aria-hidden={!isStageVisible}
      style={containerStyle}
      className={isStageVisible ? 'overflow-hidden bg-surface-base' : undefined}
    >
      <GameIframeHost
        key={`${target.channelId}:${joinedRoom.gameId}:${joinedRoom.roomId}`}
        gameId={joinedRoom.gameId}
        version={joinedRoom.version}
        roomId={joinedRoom.roomId}
        channelId={target.channelId}
        spaceId={target.spaceId}
        capabilities={gameMeta?.capabilities}
        realtimeAllowed={joinedRoom.features?.realtime === 1}
        title={gameMeta?.name ?? joinedRoom.gameId}
        className="w-full h-full border-0 block"
      />
      {immersive && isStageVisible && <GameImmersiveControls />}
    </div>,
    hostElement,
  );
}
