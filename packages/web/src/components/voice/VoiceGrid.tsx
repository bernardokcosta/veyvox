import { useEffect, useMemo, useState, type MouseEvent, type RefObject } from 'react';
import { useTranslation } from 'react-i18next';
import { VoiceUser } from './VoiceUser';
import { StreamTile } from './StreamTile';
import { useVoiceStore } from '../../stores/voiceStore';
import { deriveGridTiles, findFocusedTile } from '../../hooks/useLiveKit';
import { useTileDrag, type TileZone } from '../../hooks/useTileDrag';
import type { ParticipantInfo, StreamTile as StreamGridTile } from '../../hooks/useLiveKit';
import { useGameStore } from '../../stores/gameStore';
import { GameTile } from '../games/GameTile';
import { GameStage } from '../games/GameStage';
import { useGamePresentationStore } from '../games/gamePresentation';
import type { ContextMenuItem } from '../../stores/contextMenuStore';
import { TileGrid } from './TileGrid';
import { VoiceStage } from './VoiceStage';
import { MembersStrip } from './MembersStrip';
import { moveTile, orderTiles, resolveStagedKeys, swapTileOrder, swapTiles, type MosaicTile } from '../../utils/tileArrangement';
import { useStreamFullscreenClicks } from '../../hooks/useStreamFullscreenClicks';
import { toggleStreamFullscreen } from '../../utils/voiceActions';
import { NOTHING_HIDDEN } from '../../utils/ownView';
import { receivesCamera } from '../../utils/receiveVideoMode';
import { VOICE_CHROME_ATTR, VOICE_CHROME_IDLE, VOICE_CHROME_SHOWN } from '../../hooks/usePointerReveal';
import { countWork } from '../../utils/gamePerf';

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
  /**
   * Follow `voiceStore.voiceLayout` and let the user move tiles. Off by
   * default: only a layout that also shows `VoiceLayoutButton` turns it on,
   * and native drag and drop does not work by touch.
   */
  arrangeable?: boolean;
}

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

export function VoiceGrid({ participants, fullscreen = false, chromeRevealed = false, videoFilterRef, streamFullscreen = false, applyOwnView = false, arrangeable = false }: VoiceGridProps) {
  countWork('render VoiceGrid');
  const { t } = useTranslation(['voice', 'common']);
  const focusedParticipantId = useVoiceStore((s) => s.focusedParticipantId);
  const setFocusedParticipant = useVoiceStore((s) => s.setFocusedParticipant);
  const watchingStreams = useVoiceStore((s) => s.watchingStreams);
  const hideNonVideo = useVoiceStore((s) => s.hideNonVideoParticipants);
  const setHideNonVideo = useVoiceStore((s) => s.setHideNonVideoParticipants);
  const unwatchedCameras = useVoiceStore((s) => s.unwatchedCameras);
  const receiveVideoMode = useVoiceStore((s) => s.receiveVideoMode);
  const received = useMemo(() => ({ receiveVideoMode, unwatchedCameras }), [receiveVideoMode, unwatchedCameras]);
  const ownViewHidden = useVoiceStore((s) => (applyOwnView ? s.ownViewHidden : NOTHING_HIDDEN));
  const channelId = useVoiceStore(s => s.currentVoiceChannelId);
  const layout = useVoiceStore((s) => (arrangeable ? s.voiceLayout : 'grid'));
  const { tileOrder, stagedTiles } = useVoiceStore((s) => s.tileArrangement);
  const setTileArrangement = useVoiceStore((s) => s.setTileArrangement);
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
  const gameFillsScreen = useGamePresentationStore((s) => s.applied.immersive);
  const pluginStageActive = isPluginChannel && !!pluginJoinedRoom && pluginFocused;

  const tiles = useMemo<MosaicTile[]>(() => {
    const callTiles = deriveGridTiles(participants, ownViewHidden);
    const visible = hideNonVideo ? callTiles.filter((tile) =>
      tile.kind === 'stream' || hasVisibleCamera(tile.participant, received),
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
    const mosaic = [...visible, ...roomTiles, ...stageTiles];
    return arrangeable ? orderTiles(mosaic, tileOrder) : mosaic;
  }, [participants, ownViewHidden, activePluginRooms, pluginJoinedRoom, pluginStageActive, hideNonVideo, received, arrangeable, tileOrder]);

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
    || (focusedTile?.kind === 'user' && hasVisibleCamera(focusedTile.participant, received)));
  const focusKey = focusedTile?.key;
  // The fullscreen call's header and control bar float over the strip's
  // surroundings: over a video that fills the screen, and over the stage.
  const stripOverlay = edgeToEdge || (fullscreen && !focusedTile && layout !== 'grid');
  const [strip, setStrip] = useState({ focusKey, stripOverlay, hidden: stripOverlay });
  const sameFocus = strip.focusKey === focusKey && strip.stripOverlay === stripOverlay;
  const stripHidden = sameFocus ? strip.hidden : stripOverlay;
  if (!sameFocus) setStrip({ focusKey, stripOverlay, hidden: stripHidden });

  const handleDropOnTile = (dragged: string, target: string) => {
    if (layout !== 'grid' && !focusedTile) {
      setTileArrangement(swapTiles(tiles, stagedTiles, dragged, target));
      return;
    }
    setTileArrangement({ tileOrder: swapTileOrder(tiles, dragged, target) });
    // Trading places with the focused tile hands it the large view.
    if (focusedTile?.key === dragged) setFocusedParticipant(target);
    else if (focusedTile?.key === target) setFocusedParticipant(dragged);
  };
  const handleDropOnZone = (dragged: string, zone: TileZone) => {
    setTileArrangement(moveTile(tiles, stagedTiles, dragged, zone));
  };
  const drag = useTileDrag({
    enabled: arrangeable,
    tileKeys: tiles.map((tile) => tile.key),
    onDropOnTile: handleDropOnTile,
    onDropOnZone: handleDropOnZone,
  });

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
              className="mt-3 rounded-lg px-3 py-2 touch:min-h-10 text-sm font-medium bg-accent-primary/20 text-txt-primary hover:bg-accent-primary/30"
            >
              {t('voice:grid.showAllParticipants')}
            </button>
          )}
        </div>
      </div>
    );
  }

  const idleChrome = chromeRevealed ? VOICE_CHROME_SHOWN : VOICE_CHROME_IDLE;
  const focusedChrome = edgeToEdge ? idleChrome : undefined;
  const stagedKeys = layout !== 'grid' && !focusedTile ? resolveStagedKeys(tiles, stagedTiles) : null;
  const chromeAttrs = edgeToEdge ? { [VOICE_CHROME_ATTR]: '' } : {};
  const chromeHitArea = chromeRevealed ? 'pointer-events-auto' :
    'pointer-events-none focus:pointer-events-auto [@media(hover:none)]:pointer-events-auto [@media(any-pointer:coarse)]:pointer-events-auto';
  const offersFullscreen = (tile: MosaicTile) => streamFullscreen && canFullscreenStream(tile, watchingStreams);
  /** On the stage layouts, the right-click way to do what dragging between the two zones does. */
  const stageMenuItem = (tile: MosaicTile): ContextMenuItem | undefined => {
    if (!stagedKeys) return undefined;
    const isStaged = stagedKeys.has(tile.key);
    return {
      key: 'stage-toggle',
      type: 'action',
      label: isStaged ? t('voice:layout.moveToStrip') : t('voice:layout.moveToStage'),
      onClick: () => setTileArrangement(moveTile(tiles, stagedTiles, tile.key, isStaged ? 'strip' : 'stage')),
    };
  };
  const renderTile = (tile: MosaicTile, opts?: { large?: boolean; chrome?: string; fullscreenAction?: boolean }) =>
    tile.kind === 'game-stage' ? (
      <GameStage />
    ) : tile.kind === 'game-room' ? (
      opts?.large ? <GameStage /> : <GameTile room={tile.room} />
    ) : tile.kind === 'user' ? (
      <VoiceUser tile={tile} large={opts?.large} still={isFocusedGame} fullscreenChrome={opts?.chrome} layoutMenuItem={stageMenuItem(tile)} />
    ) : (
      <StreamTile
        tile={tile}
        large={opts?.large}
        still={isFocusedGame}
        fullscreenChrome={opts?.chrome}
        hasFullscreenAction={opts?.fullscreenAction}
        layoutMenuItem={stageMenuItem(tile)}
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
  /**
   * On the stage, a button inside a tile ("Watch Stream") only does its own
   * job. Focusing the tile as well, as the grid does, would leave the stage
   * the user is filling with several streams.
   */
  const isStageButtonPress = (e: MouseEvent) =>
    stagedKeys !== null && e.target instanceof Element && e.target.closest('button') !== null;
  const handleTileClick = (e: MouseEvent, tile: MosaicTile) => {
    if (isStageButtonPress(e)) return;
    if (offersFullscreen(tile) && isFullscreenDoubleClick(e)) {
      useGameStore.getState().setFocused(false);
      toggleStreamFullscreen(tile.key);
      return;
    }
    focusTile(tile);
  };

  /**
   * Drag feedback for a tile's wrapper. Avatars let the pointer through so that
   * a drag starting on one moves the tile and not the picture. The drop ring
   * sits outside the tile, clear of its speaking ring.
   */
  const dragClass = (tile: MosaicTile, hoverClassName: string) => arrangeable
    ? `[&_img]:pointer-events-none ${drag.isDragged(tile.key) ? 'opacity-40' : hoverClassName} ${
      drag.isOverTile(tile.key) ? 'ring-4 ring-accent-primary ring-offset-[3px] ring-offset-surface-base rounded-xl' : ''}`
    : hoverClassName;

  const renderCell = (tile: MosaicTile) => {
    const fullscreenAction = offersFullscreen(tile);
    return (
      <div
        key={tile.key}
        {...drag.tileProps(tile.key)}
        onClick={(e) => handleTileClick(e, tile)}
        className={`relative group/tile cursor-pointer transition-opacity ${dragClass(tile, 'hover:opacity-90')}`}
      >
        {renderTile(tile, { fullscreenAction })}
        {/* Shown on hover, always on touch-capable pointers, and on keyboard focus. */}
        {fullscreenAction && (
          <button
            onClick={(e) => {
              useGameStore.getState().setFocused(false);
              onFullscreenButton(e, tile.key);
            }}
            className="absolute top-2 right-2 z-10 h-6 w-6 touch-hit bg-black/60 hover:bg-black/80 rounded-md flex items-center justify-center text-white/80 hover:text-white transition-opacity duration-200 opacity-0 group-hover/tile:opacity-100 focus-visible:opacity-100 [@media(hover:none)]:opacity-100 [@media(any-pointer:coarse)]:opacity-100"
            title={t('voice:controls.fullscreen')}
            aria-label={t('voice:controls.fullscreen')}
          >
            <FullscreenIcon exit={false} size={14} />
          </button>
        )}
      </div>
    );
  };

  const renderStrip = (stripTiles: MosaicTile[], side: boolean) => stripTiles.length > 0 && (
    <MembersStrip
      tiles={stripTiles}
      side={side}
      hidden={stripHidden}
      onHiddenChange={(hidden) => setStrip({ focusKey, stripOverlay, hidden })}
      overlayChrome={stripOverlay ? idleChrome : undefined}
      overlayHitArea={chromeHitArea}
      drag={drag}
      isDropZone={stagedKeys !== null}
      renderThumbnail={(tile, sizeClassName) => (
        <div
          key={tile.key}
          {...drag.tileProps(tile.key)}
          onClick={(e) => {
            if (!isStageButtonPress(e)) focusTile(tile);
          }}
          className={`${sizeClassName} cursor-pointer transition-opacity ${dragClass(tile, 'hover:opacity-80')}`}
        >
          {renderTile(tile)}
        </div>
      )}
    />
  );

  // Focus mode: one large tile + bottom strip
  if (focusedTile) {
    const otherTiles = tiles.filter((t) => t.key !== focusedTile.key);
    const fullscreenAction = offersFullscreen(focusedTile);
    const fullscreenLabel = t(fullscreen ? 'voice:controls.exitFullscreen' : 'voice:controls.fullscreen');
    const cornerButton = `h-7 rounded-lg flex items-center text-white/70 hover:text-white transition-colors ${edgeToEdge
      ? `glass-bubble ${chromeHitArea}`
      : 'bg-black/60 hover:bg-black/80'}`;
    const returnsToGrid = layout === 'grid';
    const reserveCallBar = edgeToEdge && !stripHidden && otherTiles.length > 0;
    return (
      <div className={`flex-1 min-h-0 flex flex-col overflow-hidden relative${isFocusedGame ? ' juno-focus-layout' : ''}${edgeToEdge ? ' bg-black' : ''}${reserveCallBar ? ' pb-24' : ''}`}>
        {/* Main focused view */}
        <div
          data-testid="focused-tile-container"
          // A game keeps the pointer to itself: dragging on its board plays it.
          {...(isFocusedGame ? {} : drag.tileProps(focusedTile.key))}
          className={`flex-1 min-h-0 relative ${edgeToEdge ? '' : 'p-2'} ${isFocusedGame ? 'flex flex-col' : `cursor-pointer ${dragClass(focusedTile, '')}`}`}
          onClick={isFocusedGame ? undefined : (e) => {
            if (fullscreenAction) onFocusedStreamClick(e, focusedTile.key);
            else setFocusedParticipant(null);
          }}
          title={isFocusedGame || edgeToEdge ? undefined : t(returnsToGrid ? 'voice:grid.returnToGridHint' : 'voice:layout.returnToStageHint')}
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
            title={t(returnsToGrid ? 'voice:grid.backToGrid' : 'voice:layout.backToStage')}
          >
            <svg
              width="16"
              height="16"
              viewBox="0 0 24 24"
              fill="currentColor"
            >
              <path d="M3 3h8v8H3V3zm0 10h8v8H3v-8zm10-10h8v8h-8V3zm0 10h8v8h-8v-8z" />
            </svg>
            <span className="text-xs font-medium">{t(returnsToGrid ? 'voice:grid.gridButton' : 'voice:layout.stage')}</span>
          </button></div>}
        </div>

        {/* Behind a game that fills the screen the other tiles are not drawn. Without their
            <video> LiveKit's adaptive stream also pauses the cameras and shares, until they return. */}
        {!(isFocusedGame && gameFillsScreen) && renderStrip(otherTiles, false)}
      </div>
    );
  }

  if (stagedKeys) {
    const side = layout === 'stage-side';
    const reserveCallBar = fullscreen && !stripHidden && !side && stagedKeys.size < tiles.length;
    return (
      <VoiceStage
        tiles={tiles.filter((tile) => stagedKeys.has(tile.key))}
        side={side}
        reserveCallBar={reserveCallBar}
        drag={drag}
        renderCell={renderCell}
        strip={renderStrip(tiles.filter((tile) => !stagedKeys.has(tile.key)), side)}
      />
    );
  }

  return <TileGrid count={tiles.length}>{tiles.map(renderCell)}</TileGrid>;
}

function hasVisibleCamera(participant: ParticipantInfo, received: Parameters<typeof receivesCamera>[0]): boolean {
  return participant.isCameraOn && (participant.isLocal || receivesCamera(received, participant.userId));
}
