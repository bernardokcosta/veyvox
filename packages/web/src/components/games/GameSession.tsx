import { useEffect, useMemo, useRef } from 'react';
import { createPortal } from 'react-dom';
import { useAuthStore } from '../../stores/authStore';
import { useGameStore } from '../../stores/gameStore';
import { useSpaceStore } from '../../stores/spaceStore';
import { useVoiceStore } from '../../stores/voiceStore';
import { usePortalContainer } from '../../hooks/usePortalContainer';
import { broadcastVoiceStatus } from '../../utils/voice';
import { GameIframeHost } from './GameIframeHost';
import { useGameStageAnchor } from './gameStageAnchor';

const SAFETY_REFRESH_MS = 30_000;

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
 * - Announces entering, changing and leaving a room with the voice status, so everyone
 *   who can see the channel knows who is playing.
 */
export function GameSession() {
  const userId = useAuthStore((s) => s.user?.id);
  const channelId = useVoiceStore((s) => s.currentVoiceChannelId);
  const connected = useVoiceStore(
    (s) => s.isLiveKitConnected && s.voiceConnectionStatus === 'connected',
  );
  const channel = useSpaceStore((s) =>
    channelId ? s.spaceChannelIndex.get(channelId) : undefined,
  );
  const supported = useGameStore((s) => s.supported);
  const joinedRoom = useGameStore((s) => s.joinedRoom);
  const focused = useGameStore((s) => s.focused);
  const availableGames = useGameStore((s) => s.availableGames);
  const stageMounted = useGameStageAnchor((s) => s.mounted);
  const stageRect = useGameStageAnchor((s) => s.rect);
  const portalContainer = usePortalContainer();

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

  if (!target || !connected || !joinedRoom) return null;

  const gameMeta = availableGames.find((g) => g.id === joinedRoom.gameId);
  const isStageVisible = focused && stageMounted;

  const containerStyle: React.CSSProperties =
    isStageVisible && stageRect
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
        title={gameMeta?.name ?? joinedRoom.gameId}
        className="w-full h-full border-0 block"
      />
    </div>,
    portalContainer,
  );
}
