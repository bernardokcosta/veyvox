import { useEffect, useMemo, useState, type MouseEvent, type RefObject } from 'react';
import { useTranslation } from 'react-i18next';
import { VoiceUser } from './VoiceUser';
import { StreamTile } from './StreamTile';
import { useVoiceStore } from '../../stores/voiceStore';
import { deriveGridTiles, findFocusedTile } from '../../hooks/useLiveKit';
import { useGridLayout } from '../../hooks/useGridLayout';
import type { ParticipantInfo, GridTile, StreamTile as StreamGridTile } from '../../hooks/useLiveKit';
import { useTrackStats } from '../../hooks/useTrackStats';
import { useGameStore } from '../../stores/gameStore';
import { GameTile } from '../games/GameTile';
import { GameStage } from '../games/GameStage';
import type { GameRoomSummary } from '@veyvox/shared/src/games';
import { useStreamFullscreenClicks } from '../../hooks/useStreamFullscreenClicks';
import { toggleStreamFullscreen } from '../../utils/voiceActions';
import { NOTHING_HIDDEN } from '../../utils/ownView';
import { VOICE_CHROME_ATTR, VOICE_CHROME_IDLE, VOICE_CHROME_SHOWN } from '../../hooks/usePointerReveal';

interface VoiceGridProps {
  participants: ParticipantInfo[];
  fullscreen?: boolean;
  chromeRevealed?: boolean;
  videoFilterRef?: RefObject<HTMLButtonElement | null>;
  /**
   * Offer per-stream fullscreen: a corner button on every watched remote
   * stream, and double-click on it. Off by default; only the desktop layout,
   * which owns the voice container the Fullscreen API acts on, turns it on.
   */
  streamFullscreen?: boolean;
  /**
   * Leave out the user's own tiles they hid (`voiceStore.ownViewHidden`).
   * Off by default: only a layout that also shows `OwnViewControl` may turn it
   * on, or the user would have no way to bring their tile back.
   */
  applyOwnView?: boolean;
}

type MosaicTile =
  | GridTile
  | { kind: 'game-room'; key: string; room: GameRoomSummary }
  | { kind: 'game-stage'; key: string };

/**
 * A tile can go fullscreen on its own when it is a remote screen share the
 * viewer is watching and its video is live. Own streams and streams not yet
 * joined show a placeholder, which there is nothing to enlarge in.
 */
function canFullscreenStream(tile: MosaicTile, watchingStreams: ReadonlySet<string>): tile is StreamGridTile {
  return tile.kind === 'stream'
    && !tile.participant.isLocal
    && watchingStreams.has(tile.participant.userId)
    && tile.screenTrack?.readyState === 'live';
}

function FullscreenIcon({ exit, size }: { exit: boolean; size: number }) {
  return (
    <svg width={size} height={size} viewBox="0 0 24 24" fill="currentColor" aria-hidden="true">
      {exit
        ? <path d="M5 16h3v3h2v-5H5v2zm3-8H5v2h5V5H8v3zm6 11h2v-3h3v-2h-5v5zm2-11V5h-2v5h5V8h-3z" />
        : <path d="M7 14H5v5h5v-2H7v-3zm-2-4h2V7h3V5H5v5zm12 7h-3v2h5v-5h-2v3zM14 5v2h3v3h2V5h-5z" />}
    </svg>
  );
}

export function VoiceGrid({ participants, fullscreen = false, chromeRevealed = false, videoFilterRef, streamFullscreen = false, applyOwnView = false }: VoiceGridProps) {
  const { t } = useTranslation(['voice', 'common']);
  const focusedParticipantId = useVoiceStore((s) => s.focusedParticipantId);
  const setFocusedParticipant = useVoiceStore((s) => s.setFocusedParticipant);
  const watchingStreams = useVoiceStore((s) => s.watchingStreams);
  const hideNonVideo = useVoiceStore((s) => s.hideNonVideoParticipants);
  const setHideNonVideo = useVoiceStore((s) => s.setHideNonVideoParticipants);
  const unwatchedCameras = useVoiceStore((s) => s.unwatchedCameras);
  const ownViewHidden = useVoiceStore((s) => (applyOwnView ? s.ownViewHidden : NOTHING_HIDDEN));
  const channelId = useVoiceStore(s => s.currentVoiceChannelId);
  const { isFullscreenDoubleClick, onFullscreenButton, onFocusedStreamClick } = useStreamFullscreenClicks();

  const pluginTargetChannelId = useGameStore(s => s.target?.channelId);
  const pluginRooms = useGameStore(s => s.channelRooms);
  const pluginJoinedRoom = useGameStore(s => s.joinedRoom);
  const pluginFocused = useGameStore(s => s.focused);
  const isPluginChannel = !!channelId && pluginTargetChannelId === channelId;
  const activePluginRooms = useMemo(
    () => (isPluginChannel ? pluginRooms : []),
    [isPluginChannel, pluginRooms],
  );
  const pluginStageActive = isPluginChannel && !!pluginJoinedRoom && pluginFocused;

  const tiles = useMemo<MosaicTile[]>(() => {
    const callTiles = deriveGridTiles(participants, ownViewHidden);
    const visible = hideNonVideo ? callTiles.filter((tile) =>
      tile.kind === 'stream' || hasVisibleCamera(tile.participant, unwatchedCameras),
    ) : callTiles;
    const roomTiles: MosaicTile[] = activePluginRooms.map((room) => ({
      kind: 'game-room' as const,
      key: `game:${room.gameId}:${room.roomId}`,
      room,
    }));
    const joinedKey = pluginJoinedRoom
      ? `game:${pluginJoinedRoom.gameId}:${pluginJoinedRoom.roomId}`
      : null;
    const stageTiles: MosaicTile[] =
      pluginStageActive && joinedKey && !roomTiles.some((t) => t.key === joinedKey)
        ? [{ kind: 'game-stage' as const, key: joinedKey }]
        : [];
    return [
      ...visible,
      ...roomTiles,
      ...stageTiles,
    ];
  }, [participants, ownViewHidden, activePluginRooms, pluginJoinedRoom, pluginStageActive, hideNonVideo, unwatchedCameras]);
  const shouldCollectStreamStats = tiles.some((tile) =>
    tile.kind === 'stream'
    && (tile.participant.isLocal || watchingStreams.has(tile.participant.userId)),
  );
  // One WebRTC poller feeds every stream tile. Running useTrackStats inside
  // each tile multiplied full PeerConnection scans by the number of streams.
  const streamStats = useTrackStats(shouldCollectStreamStats);

  const { cols, tileWidth, tileHeight, ref: gridRef } = useGridLayout(tiles.length);

  const focusedPluginKey = pluginStageActive && pluginJoinedRoom
    ? `game:${pluginJoinedRoom.gameId}:${pluginJoinedRoom.roomId}`
    : null;
  const focusedTile = focusedPluginKey
    ? tiles.find((t) => t.key === focusedPluginKey) ?? null
    : focusedParticipantId
        ? findFocusedTile(tiles, focusedParticipantId)
        : null;
  const isFocusedGame = focusedTile?.kind === 'game-room' || focusedTile?.kind === 'game-stage';
  const edgeToEdge = fullscreen && (focusedTile?.kind === 'stream'
    || (focusedTile?.kind === 'user' && hasVisibleCamera(focusedTile.participant, unwatchedCameras)));
  const focusKey = focusedTile?.key;
  const [strip, setStrip] = useState({ focusKey, edgeToEdge, hidden: edgeToEdge });
  const sameFocus = strip.focusKey === focusKey && strip.edgeToEdge === edgeToEdge;
  const stripHidden = sameFocus ? strip.hidden : edgeToEdge;
  if (!sameFocus) setStrip({ focusKey, edgeToEdge, hidden: stripHidden });

  // Keep the stored focus on a tile that can be shown:
  // - a participant's own key that now resolves to the stream tile standing
  //   for them (they started sharing with the camera off) becomes that tile's
  //   key, so the focus follows the person;
  // - a docked stream tile beside its sharer's own tile is dropped once its
  //   video is not live. One standing for its sharer stays, placeholder
  //   included, and in fullscreen the watch action remains available while a
  //   screen track attaches;
  // - a tile that is gone (share ended, filtered out, own tile hidden) is
  //   dropped, so that showing it again does not bring the focused view back.
  useEffect(() => {
    if (!focusedParticipantId) return;
    const focused = findFocusedTile(tiles, focusedParticipantId);
    if (!focused) {
      const isHiddenSelf = ownViewHidden.tile && participants.some((p) => p.isLocal && p.identity === focusedParticipantId);
      if (hideNonVideo || isHiddenSelf || focusedParticipantId.endsWith(':stream')) setFocusedParticipant(null);
    } else if (focused.key !== focusedParticipantId) {
      setFocusedParticipant(focused.key);
    } else if (focused.kind === 'stream' && !focused.representsParticipant && !fullscreen && focused.screenTrack?.readyState !== 'live') {
      setFocusedParticipant(null);
    }
  }, [tiles, participants, ownViewHidden, fullscreen, hideNonVideo, focusedParticipantId, setFocusedParticipant]);

  if (tiles.length === 0) {
    return (
      <div className="flex-1 flex items-center justify-center">
        <div className="text-center">
          <svg
            width="48"
            height="48"
            viewBox="0 0 24 24"
            fill="currentColor"
            className="text-txt-tertiary/40 mx-auto mb-3"
          >
            <path d="M11 5L6 9H2V15H6L11 19V5ZM15.54 8.46C16.48 9.4 17 10.67 17 12S16.48 14.6 15.54 15.54L14.12 14.12C14.69 13.55 15 12.79 15 12S14.69 10.45 14.12 9.88L15.54 8.46Z" />
          </svg>
          <p className="text-txt-tertiary text-sm">
            {t(hideNonVideo ? 'voice:grid.noVideoParticipants' : 'voice:grid.waitingForOthers')}
          </p>
          {hideNonVideo && (
            <button
              type="button"
              onClick={() => {
                videoFilterRef?.current?.focus();
                setHideNonVideo(false);
              }}
              className="mt-3 rounded-lg px-3 py-2 text-sm font-medium bg-accent-primary/20 text-txt-primary hover:bg-accent-primary/30"
            >
              {t('voice:grid.showAllParticipants')}
            </button>
          )}
        </div>
      </div>
    );
  }

  const focusedChrome = edgeToEdge ? (chromeRevealed ? VOICE_CHROME_SHOWN : VOICE_CHROME_IDLE) : undefined;
  const chromeAttrs = edgeToEdge ? { [VOICE_CHROME_ATTR]: '' } : {};
  const chromeHitArea = chromeRevealed ? 'pointer-events-auto' :
    'pointer-events-none focus:pointer-events-auto [@media(hover:none)]:pointer-events-auto [@media(any-pointer:coarse)]:pointer-events-auto';
  const offersFullscreen = (tile: MosaicTile) => streamFullscreen && canFullscreenStream(tile, watchingStreams);
  const renderTile = (tile: MosaicTile, opts?: { large?: boolean; chrome?: string; fullscreenAction?: boolean }) =>
    tile.kind === 'game-stage' ? (
      <GameStage />
    ) : tile.kind === 'game-room' ? (
      opts?.large ? <GameStage /> : <GameTile room={tile.room} />
    ) : tile.kind === 'user' ? (
      <VoiceUser tile={tile} large={opts?.large} fullscreenChrome={opts?.chrome} />
    ) : (
      <StreamTile
        tile={tile}
        large={opts?.large}
        stats={streamStats}
        fullscreenChrome={opts?.chrome}
        hasFullscreenAction={opts?.fullscreenAction}
      />
    );
  const focusTile = (tile: MosaicTile) => {
    if (tile.kind === 'game-room' || tile.kind === 'game-stage') {
      // Explicit join/return actions live inside GameTile; never auto-join on bare tile click.
      return;
    }
    useGameStore.getState().setFocused(false);
    setFocusedParticipant(tile.key);
  };
  const handleGridTileClick = (e: MouseEvent, tile: MosaicTile) => {
    if (offersFullscreen(tile) && isFullscreenDoubleClick(e)) {
      useGameStore.getState().setFocused(false);
      toggleStreamFullscreen(tile.key);
      return;
    }
    focusTile(tile);
  };

  // Focus mode: one large tile + bottom strip
  if (focusedTile) {
    const otherTiles = tiles.filter((t) => t.key !== focusedTile.key);
    const fullscreenAction = offersFullscreen(focusedTile);
    const fullscreenLabel = t(fullscreen ? 'voice:controls.exitFullscreen' : 'voice:controls.fullscreen');
    const cornerButton = `h-7 rounded-lg flex items-center text-white/70 hover:text-white transition-colors ${edgeToEdge
      ? `glass-bubble ${chromeHitArea}`
      : 'bg-black/60 hover:bg-black/80'}`;
    const reserveCallBar = edgeToEdge && !stripHidden && otherTiles.length > 0;
    return (
      <div className={`flex-1 min-h-0 flex flex-col overflow-hidden relative${isFocusedGame ? ' juno-focus-layout' : ''}${edgeToEdge ? ' bg-black' : ''}${reserveCallBar ? ' pb-24' : ''}`}>
        {/* Main focused view */}
        <div
          data-testid="focused-tile-container"
          className={`flex-1 min-h-0 relative ${edgeToEdge ? '' : 'p-2'} ${isFocusedGame ? 'flex flex-col' : 'cursor-pointer'}`}
          onClick={isFocusedGame ? undefined : (e) => {
            if (fullscreenAction) onFocusedStreamClick(e, focusedTile.key);
            else setFocusedParticipant(null);
          }}
          title={isFocusedGame || edgeToEdge ? undefined : t('voice:grid.returnToGridHint')}
        >
          {renderTile(focusedTile, { large: true, chrome: focusedChrome, fullscreenAction })}
          {/* Corner actions — top-right: fullscreen (when offered), then Grid */}
          {!isFocusedGame && <div
            {...chromeAttrs}
            data-testid="focused-tile-actions"
            className={`absolute right-4 z-10 flex items-center gap-2 ${edgeToEdge ? `top-[var(--call-chrome-top,3.5rem)] pointer-events-none transition-opacity ${focusedChrome}` : 'top-4'}`}
          >{fullscreenAction && <button
            onClick={(e) => onFullscreenButton(e, focusedTile.key)}
            className={`w-7 justify-center ${cornerButton}`}
            title={fullscreenLabel}
            aria-label={fullscreenLabel}
          >
            <FullscreenIcon exit={fullscreen} size={16} />
          </button>}<button
            onClick={(e) => {
              e.stopPropagation();
              setFocusedParticipant(null);
            }}
            className={`px-3 gap-2 ${cornerButton}`}
            title={t('voice:grid.backToGrid')}
          >
            <svg
              width="16"
              height="16"
              viewBox="0 0 24 24"
              fill="currentColor"
            >
              <path d="M3 3h8v8H3V3zm0 10h8v8H3v-8zm10-10h8v8h-8V3zm0 10h8v8h-8v-8z" />
            </svg>
            <span className="text-xs font-medium">{t('voice:grid.gridButton')}</span>
          </button></div>}
        </div>

        {/* Centered Hide/Show Members button — divider between focused tile and strip */}
        {otherTiles.length > 0 && (
          <div
            {...chromeAttrs}
            className={`juno-focus-toggle flex justify-center flex-shrink-0 py-1 ${edgeToEdge ? `pointer-events-none transition-opacity ${focusedChrome}` : ''} ${
              edgeToEdge && stripHidden ? 'absolute inset-x-0 bottom-24 z-10' : ''}`}
          >
            <button
              onClick={(e) => {
                e.stopPropagation();
                setStrip({ focusKey, edgeToEdge, hidden: !stripHidden });
              }}
              className={`px-4 py-1 rounded-full flex items-center gap-2 text-white/60 hover:text-white transition-colors text-xs ${edgeToEdge
                ? `glass-bubble ${chromeHitArea}`
                : 'bg-black/50 hover:bg-black/70'}`}
              aria-expanded={!stripHidden}
              title={stripHidden ? t('voice:grid.showMembers') : t('voice:grid.hideMembers')}
            >
              <svg width="14" height="14" viewBox="0 0 24 24" fill="currentColor">
                {stripHidden
                  ? <path d="M7 14l5-5 5 5z" />
                  : <path d="M7 10l5 5 5-5z" />
                }
              </svg>
              <svg width="14" height="14" viewBox="0 0 24 24" fill="currentColor">
                <path d="M14 8.00598C14 10.211 12.206 12.006 10 12.006C7.795 12.006 6 10.211 6 8.00598C6 5.80098 7.794 4.00598 10 4.00598C12.206 4.00598 14 5.80098 14 8.00598ZM2 19.006C2 15.473 5.29 13.006 10 13.006C14.711 13.006 18 15.473 18 19.006V20.006H2V19.006ZM20 20.006H22V19.006C22 16.451 20.178 14.471 17.532 13.471C19.461 14.601 20 16.561 20 19.006V20.006Z" />
              </svg>
              <span>{stripHidden ? t('voice:grid.showMembers') : t('voice:grid.hideMembers')}</span>
            </button>
          </div>
        )}

        {/* Bottom strip of other tiles */}
        {!stripHidden && otherTiles.length > 0 && (
          <div className="juno-focus-strip h-[120px] max-h-[calc(20*var(--app-vh))] min-h-[80px] flex-shrink-0 flex items-center justify-center gap-2 p-2 bg-surface-base/50 overflow-x-auto no-scrollbar">
            {otherTiles.map((t) => (
              <div
                key={t.key}
                onClick={() => focusTile(t)}
                className="h-full aspect-video flex-shrink-0 cursor-pointer hover:opacity-80 transition-opacity"
              >
                {renderTile(t)}
              </div>
            ))}
          </div>
        )}
        {edgeToEdge && !stripHidden && otherTiles.length > 0 && <div className="h-24 shrink-0" />}
      </div>
    );
  }

  // Default grid mode — container-aware layout via ResizeObserver
  return (
    <div ref={gridRef} className="flex-1 overflow-hidden min-h-0">
      <div
        className="grid h-full w-full"
        style={{
          gridTemplateColumns: `repeat(${cols}, ${tileWidth}px)`,
          gridAutoRows: `${tileHeight}px`,
          gap: '8px',
          justifyContent: 'center',
          alignContent: 'center',
        }}
      >
        {tiles.map((tile) => {
          const fullscreenAction = offersFullscreen(tile);
          return (
            <div
              key={tile.key}
              onClick={(e) => handleGridTileClick(e, tile)}
              className="relative group/tile cursor-pointer hover:opacity-90 transition-opacity"
            >
              {renderTile(tile, { fullscreenAction })}
              {/* Shown on hover, always on touch-capable pointers, and on keyboard focus. */}
              {fullscreenAction && (
                <button
                  onClick={(e) => {
                    useGameStore.getState().setFocused(false);
                    onFullscreenButton(e, tile.key);
                  }}
                  className="absolute top-2 right-2 z-10 h-6 w-6 bg-black/60 hover:bg-black/80 rounded-md flex items-center justify-center text-white/80 hover:text-white transition-opacity duration-200 opacity-0 group-hover/tile:opacity-100 focus-visible:opacity-100 [@media(hover:none)]:opacity-100 [@media(any-pointer:coarse)]:opacity-100"
                  title={t('voice:controls.fullscreen')}
                  aria-label={t('voice:controls.fullscreen')}
                >
                  <FullscreenIcon exit={false} size={14} />
                </button>
              )}
            </div>
          );
        })}
      </div>
    </div>
  );
}

function hasVisibleCamera(participant: ParticipantInfo, unwatchedCameras: ReadonlySet<string>): boolean {
  return participant.isCameraOn && (participant.isLocal || !unwatchedCameras.has(participant.userId));
}
