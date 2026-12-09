import { useState } from 'react';
import { useTranslation } from 'react-i18next';
import type { GameRoomSummary } from '@veyvox/shared/src/games';
import { useGameStore } from '../../stores/gameStore';
import { useJunoStore } from '../../stores/junoStore';
import { useUIStore } from '../../stores/uiStore';
import { useVoiceStore } from '../../stores/voiceStore';

export interface GameTileProps {
  room: GameRoomSummary;
  compact?: boolean;
}

const PHASE_KEYS = {
  lobby: 'voice:games.phase.lobby',
  playing: 'voice:games.phase.playing',
  finished: 'voice:games.phase.finished',
} as const;

export function GameTile({ room, compact = false }: GameTileProps) {
  const { t } = useTranslation(['voice', 'common']);
  const availableGames = useGameStore((s) => s.availableGames);
  const joinedRoom = useGameStore((s) => s.joinedRoom);

  const game = availableGames.find((g) => g.id === room.gameId);
  const gameName = game?.name ?? room.gameId;
  const coverSrc = game?.coverUrl || `/api/games/${encodeURIComponent(room.gameId)}/cover`;
  const iconSrc = game?.iconUrl || `/api/games/${encodeURIComponent(room.gameId)}/icon`;

  const [coverFailed, setCoverFailed] = useState(false);
  const [iconFailed, setIconFailed] = useState(false);

  const isJoined =
    joinedRoom?.gameId === room.gameId && joinedRoom?.roomId === room.roomId;

  const focusGameStage = () => {
    useVoiceStore.getState().setFocusedParticipant(null);
    useJunoStore.getState().setOpen(false);
    const ui = useUIStore.getState();
    if (ui.isMobile && ui.mobileStack.at(-1)?.screen !== 'voice-full') {
      ui.pushMobileScreen('voice-full');
    }
  };

  const handleJoin = (e: React.MouseEvent<HTMLButtonElement>) => {
    e.stopPropagation();
    focusGameStage();
    useGameStore.getState().joinRoom({
      gameId: room.gameId,
      version: room.version,
      roomId: room.roomId,
    });
  };

  const handleReturn = (e: React.MouseEvent<HTMLButtonElement>) => {
    e.stopPropagation();
    focusGameStage();
    useGameStore.getState().setFocused(true);
  };

  const handleLeave = (e: React.MouseEvent<HTMLButtonElement>) => {
    e.stopPropagation();
    useGameStore.getState().leaveRoom();
  };

  const phaseDotColor =
    room.phase === 'playing'
      ? 'bg-accent-mint'
      : room.phase === 'lobby'
        ? 'bg-accent-primary'
        : 'bg-txt-tertiary';

  return (
    <div
      data-testid={`game-tile-${room.roomId}`}
      className="relative h-full w-full overflow-hidden rounded-xl bg-surface-channel ring-1 ring-white/[0.07] hover:ring-accent-primary/40 transition-all duration-200 flex flex-col justify-between"
    >
      {/* Cover artwork with subtle scrim */}
      {!coverFailed ? (
        <img
          src={coverSrc}
          alt=""
          aria-hidden="true"
          onError={() => setCoverFailed(true)}
          className="absolute inset-0 w-full h-full object-cover opacity-35 scale-105 pointer-events-none select-none"
        />
      ) : !iconFailed ? (
        <img
          src={iconSrc}
          alt=""
          aria-hidden="true"
          onError={() => setIconFailed(true)}
          className="absolute inset-0 w-full h-full object-cover opacity-20 blur-sm scale-110 pointer-events-none select-none"
        />
      ) : null}
      <div
        aria-hidden="true"
        className="absolute inset-0 bg-gradient-to-t from-surface-base/95 via-surface-base/70 to-surface-base/35 pointer-events-none"
      />

      {/* Top metadata row: phase pill + player count */}
      <div className="relative z-10 flex items-center justify-between gap-2 px-3 pt-2.5">
        <span className="glass-pill inline-flex items-center gap-1.5 px-2 py-0.5 rounded-full text-[11px] font-medium text-txt-primary">
          <span className={`w-1.5 h-1.5 rounded-full ${phaseDotColor}`} aria-hidden="true" />
          {t(PHASE_KEYS[room.phase])}
        </span>
        <span className="glass-pill inline-flex items-center gap-1 px-2 py-0.5 rounded-full text-[11px] font-medium text-txt-secondary">
          <svg width="12" height="12" viewBox="0 0 24 24" fill="currentColor" aria-hidden="true">
            <path d="M16 11c1.66 0 2.99-1.34 2.99-3S17.66 5 16 5s-3 1.34-3 3 1.34 3 3 3zm-8 0c1.66 0 2.99-1.34 2.99-3S9.66 5 8 5 5 6.34 5 8s1.34 3 3 3zm0 2c-2.33 0-7 1.17-7 3.5V19h14v-2.5c0-2.33-4.67-3.5-7-3.5zm8 0c-.29 0-.62.02-.97.05 1.16.84 1.97 1.97 1.97 3.45V19h6v-2.5c0-2.33-4.67-3.5-7-3.5z" />
          </svg>
          {t('voice:games.playerCount', {
            current: room.playerCount,
            max: room.maxPlayers,
          })}
        </span>
      </div>

      {/* Bottom identity + explicit CTA */}
      <div className="relative z-10 px-3 pb-3 pt-2 flex flex-col gap-2.5">
        <div className="flex items-center gap-2.5 min-w-0">
          <div className="w-9 h-9 rounded-lg glass flex items-center justify-center shrink-0 overflow-hidden">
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
                width="20"
                height="20"
                viewBox="0 0 24 24"
                fill="currentColor"
                className="text-accent-primary"
                aria-hidden="true"
              >
                <path d="M7 5h10c2 0 3.5 1.5 4 4l1 7c.4 3-2.5 4.2-4.3 2.4L15 16H9l-2.7 2.4C4.5 20.2 1.6 19 2 16l1-7c.5-2.5 2-4 4-4ZM7 8v3H4v2h3v3h2v-3h3v-2H9V8H7Zm9 1a1.5 1.5 0 1 0 0 3 1.5 1.5 0 0 0 0-3Zm3 4a1.5 1.5 0 1 0 0 3 1.5 1.5 0 0 0 0-3Z" />
              </svg>
            )}
          </div>
          <div className="min-w-0 flex-1">
            <p className="text-sm font-semibold text-txt-primary truncate leading-tight">
              {gameName}
            </p>
            {room.hostName && !compact && (
              <p className="text-[11px] text-txt-secondary truncate mt-0.5">
                {t('voice:games.hostLabel', { name: room.hostName })}
              </p>
            )}
          </div>
        </div>

        {isJoined ? (
          <div className="flex items-center gap-1.5">
            <button
              type="button"
              onClick={handleReturn}
              className="flex-1 min-h-8 px-3 py-1.5 rounded-lg bg-accent-primary hover:bg-accent-primary-hover text-white text-xs font-semibold transition-colors focus-visible:ring-2 focus-visible:ring-accent-primary"
            >
              {t('voice:games.returnToGame')}
            </button>
            <button
              type="button"
              onClick={handleLeave}
              aria-label={t('voice:games.leaveRoom')}
              className="min-h-8 px-2.5 py-1.5 rounded-lg glass hover:bg-accent-rose/20 text-txt-secondary hover:text-txt-danger text-xs font-medium transition-colors focus-visible:ring-2 focus-visible:ring-accent-rose"
            >
              {t('voice:games.leaveShort')}
            </button>
          </div>
        ) : (
          <button
            type="button"
            onClick={handleJoin}
            className="w-full min-h-8 px-3 py-1.5 rounded-lg bg-accent-primary hover:bg-accent-primary-hover text-white text-xs font-semibold transition-colors focus-visible:ring-2 focus-visible:ring-accent-primary"
          >
            {t('voice:games.joinRoom')}
          </button>
        )}
      </div>
    </div>
  );
}
