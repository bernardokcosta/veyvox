import { useEffect, useLayoutEffect, useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { layoutRect } from '../../platform/interfaceScale';
import { useGameStore } from '../../stores/gameStore';
import { Modal } from '../ui/Modal';
import { useGameStageAnchor } from './gameStageAnchor';

const PHASE_KEYS = {
  lobby: 'voice:games.phase.lobby',
  playing: 'voice:games.phase.playing',
  finished: 'voice:games.phase.finished',
} as const;

/**
 * Focused game stage rendered inside `VoiceGrid` (desktop and mobile `voice-full`).
 *
 * Acquires a `presentView` lease while mounted so background music plays only when
 * visibly focused, and publishes the iframe slot's `layoutRect` so `GameSession`'s
 * single persistent `<GameIframeHost>` overlays this exact region without reloading.
 */
export function GameStage() {
  const { t } = useTranslation(['voice', 'common']);
  const joinedRoom = useGameStore((s) => s.joinedRoom);
  const availableGames = useGameStore((s) => s.availableGames);
  const channelRooms = useGameStore((s) => s.channelRooms);
  const slotRef = useRef<HTMLDivElement | null>(null);
  const [confirmLeaveOpen, setConfirmLeaveOpen] = useState(false);
  const [iconFailed, setIconFailed] = useState(false);

  // Lease a presented-view token so GameIframeHost enables focused audio/music.
  useEffect(() => {
    const token = Symbol('game-stage');
    useGameStore.getState().presentView(token);
    return () => {
      useGameStore.getState().unpresentView(token);
    };
  }, []);

  // Measure the slot container and report its layout rect to GameSession.
  useLayoutEffect(() => {
    const el = slotRef.current;
    if (!el) return;

    const update = () => {
      const r = layoutRect(el.getBoundingClientRect());
      useGameStageAnchor.getState().setStageSlot(true, {
        top: r.top,
        left: r.left,
        width: r.width,
        height: r.height,
      });
    };

    update();
    const ro = typeof ResizeObserver !== 'undefined' ? new ResizeObserver(update) : null;
    ro?.observe(el);
    window.addEventListener('resize', update);
    window.addEventListener('scroll', update, true);

    return () => {
      ro?.disconnect();
      window.removeEventListener('resize', update);
      window.removeEventListener('scroll', update, true);
      useGameStageAnchor.getState().setStageSlot(false, null);
    };
  }, []);

  if (!joinedRoom) return null;

  const game = availableGames.find((g) => g.id === joinedRoom.gameId);
  const roomSummary = channelRooms.find(
    (r) => r.gameId === joinedRoom.gameId && r.roomId === joinedRoom.roomId,
  );
  const gameName = game?.name ?? joinedRoom.gameId;
  const iconSrc = game?.iconUrl || `/api/games/${encodeURIComponent(joinedRoom.gameId)}/icon`;

  const handleMinimize = () => {
    useGameStore.getState().setFocused(false);
  };

  const handleConfirmLeave = () => {
    setConfirmLeaveOpen(false);
    useGameStore.getState().leaveRoom();
  };

  return (
    <div
      data-testid="game-stage"
      className="flex-1 min-h-0 w-full h-full flex flex-col rounded-xl overflow-hidden bg-surface-base ring-1 ring-white/[0.06]"
    >
      {/* Slim top bar */}
      <div className="h-11 px-3 flex items-center justify-between gap-2 bg-surface-channel/90 border-b border-white/[0.06] shrink-0">
        <div className="flex items-center gap-2 min-w-0">
          <div className="w-6 h-6 rounded-md bg-surface-base flex items-center justify-center shrink-0 overflow-hidden">
            {!iconFailed ? (
              <img
                src={iconSrc}
                alt=""
                aria-hidden="true"
                onError={() => setIconFailed(true)}
                className="w-full h-full object-cover"
              />
            ) : (
              <svg
                width="14"
                height="14"
                viewBox="0 0 24 24"
                fill="currentColor"
                className="text-accent-primary"
                aria-hidden="true"
              >
                <path d="M7 5h10c2 0 3.5 1.5 4 4l1 7c.4 3-2.5 4.2-4.3 2.4L15 16H9l-2.7 2.4C4.5 20.2 1.6 19 2 16l1-7c.5-2.5 2-4 4-4Z" />
              </svg>
            )}
          </div>
          <span className="text-sm font-semibold text-txt-primary truncate">{gameName}</span>
          {roomSummary && (
            <span className="glass-pill hidden sm:inline-flex items-center gap-1.5 px-2 py-0.5 rounded-full text-[11px] text-txt-secondary shrink-0">
              <span>{t(PHASE_KEYS[roomSummary.phase])}</span>
              <span aria-hidden="true">·</span>
              <span>
                {t('voice:games.playerCount', {
                  current: roomSummary.playerCount,
                  max: roomSummary.maxPlayers,
                })}
              </span>
            </span>
          )}
        </div>

        <div className="flex items-center gap-1.5 shrink-0">
          <button
            type="button"
            onClick={handleMinimize}
            className="h-7 px-2.5 rounded-lg glass hover:bg-interactive-hover text-xs font-medium text-txt-secondary hover:text-txt-primary transition-colors flex items-center gap-1.5 focus-visible:ring-2 focus-visible:ring-accent-primary"
          >
            <svg width="14" height="14" viewBox="0 0 24 24" fill="currentColor" aria-hidden="true">
              <path d="M3 3h8v8H3V3zm0 10h8v8H3v-8zm10-10h8v8h-8V3zm0 10h8v8h-8v-8z" />
            </svg>
            <span>{t('voice:games.minimize')}</span>
          </button>
          <button
            type="button"
            onClick={() => setConfirmLeaveOpen(true)}
            className="h-7 px-2.5 rounded-lg bg-accent-rose/15 hover:bg-accent-rose/25 text-xs font-medium text-txt-danger transition-colors focus-visible:ring-2 focus-visible:ring-accent-rose"
          >
            {t('voice:games.leaveRoom')}
          </button>
        </div>
      </div>

      {/* Full-bleed iframe slot */}
      <div
        ref={slotRef}
        data-testid="game-stage-slot"
        className="flex-1 min-h-0 w-full relative bg-surface-base"
      />

      {/* Leave room confirmation modal (never disconnects voice) */}
      <Modal
        isOpen={confirmLeaveOpen}
        onClose={() => setConfirmLeaveOpen(false)}
        maxWidth="max-w-sm"
      >
        <div role="dialog" aria-modal="true" className="space-y-4">
          <h3 className="text-base font-semibold text-txt-primary">
            {t('voice:games.leaveConfirmTitle')}
          </h3>
          <p className="text-sm text-txt-secondary leading-relaxed">
            {t('voice:games.leaveConfirm')}
          </p>
          <div className="flex items-center justify-end gap-2 pt-1">
            <button
              type="button"
              onClick={() => setConfirmLeaveOpen(false)}
              className="px-3.5 py-2 rounded-lg text-sm font-medium text-txt-secondary hover:text-txt-primary hover:bg-interactive-hover transition-colors"
            >
              {t('common:actions.cancel')}
            </button>
            <button
              type="button"
              onClick={handleConfirmLeave}
              className="px-3.5 py-2 rounded-lg text-sm font-semibold bg-accent-rose hover:bg-accent-rose/85 text-white transition-colors"
            >
              {t('voice:games.leaveRoom')}
            </button>
          </div>
        </div>
      </Modal>
    </div>
  );
}
