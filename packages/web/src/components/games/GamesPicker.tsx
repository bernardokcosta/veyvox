import { useEffect, useId, useRef, useState, type KeyboardEvent } from 'react';
import { useTranslation } from 'react-i18next';
import { useNavigate } from 'react-router-dom';
import type { AvailableGameInfo, ChannelGameRoom } from '@veyvox/shared/src/games';
import { Modal } from '../ui/Modal';
import { useUIStore } from '../../stores/uiStore';
import { useGameStore, type GameTarget } from '../../stores/gameStore';
import { useVoiceStore } from '../../stores/voiceStore';
import { useAuthStore } from '../../stores/authStore';
import { useSpaceStore } from '../../stores/spaceStore';

const PHASE_KEYS = {
  lobby: 'voice:games.phase.lobby',
  playing: 'voice:games.phase.playing',
  finished: 'voice:games.phase.finished',
} as const;

export function GamesPicker() {
  const isOpen = useUIStore((s) => s.activeModal === 'games');
  const modalData = useUIStore((s) => s.modalData);
  const closeModal = useUIStore((s) => s.closeModal);
  const target = useGameStore((s) => s.target);
  const connected = useGameStore((s) => s.connected);
  const userId = useAuthStore((s) => s.user?.id);
  const voiceChannelId = useVoiceStore((s) => s.currentVoiceChannelId);
  const voiceConnected = useVoiceStore(
    (s) => s.isLiveKitConnected && s.voiceConnectionStatus === 'connected',
  );
  const channel = useSpaceStore((s) =>
    target ? s.spaceChannelIndex.get(target.channelId) : undefined,
  );
  const navigate = useNavigate();

  const valid =
    !!target &&
    connected &&
    voiceConnected &&
    target.userId === userId &&
    target.channelId === voiceChannelId &&
    channel?.type === 'voice' &&
    target.origin === window.location.origin &&
    modalData.userId === target.userId &&
    modalData.channelId === target.channelId &&
    modalData.origin === target.origin;

  useEffect(() => {
    const ui = useUIStore.getState();
    if (isOpen && !valid && ui.activeModal === 'games' && ui.modalData === modalData) {
      closeModal();
    }
  }, [isOpen, valid, modalData, closeModal]);

  if (!isOpen || !valid) return null;

  const isContextStillValid = (expected: GameTarget): string | null => {
    const ui = useUIStore.getState();
    const game = useGameStore.getState();
    const voice = useVoiceStore.getState();
    const currentChannel = useSpaceStore.getState().spaceChannelIndex.get(expected.channelId);
    if (
      ui.activeModal !== 'games' ||
      ui.modalData !== modalData ||
      game.target !== expected ||
      !game.connected ||
      !voice.isLiveKitConnected ||
      voice.voiceConnectionStatus !== 'connected' ||
      voice.currentVoiceChannelId !== expected.channelId ||
      useAuthStore.getState().user?.id !== expected.userId ||
      currentChannel?.type !== 'voice' ||
      expected.origin !== window.location.origin
    ) {
      return null;
    }
    return currentChannel.spaceId;
  };

  const navigateToVoiceStage = (spaceId: string, channelId: string) => {
    const ui = useUIStore.getState();
    const voice = useVoiceStore.getState();
    ui.closeModal();
    voice.setFocusedParticipant(null);
    if (ui.isMobile) {
      if (ui.mobileStack.at(-1)?.screen !== 'voice-full') {
        ui.pushMobileScreen('voice-full');
      }
    } else {
      void navigate(
        `/channels/${encodeURIComponent(spaceId)}/${encodeURIComponent(channelId)}`,
      );
    }
  };

  const handleCreateAndJoin = async (gameId: string): Promise<boolean> => {
    const spaceId = isContextStillValid(target);
    if (!spaceId) return false;
    const created = await useGameStore.getState().createAndJoinRoom(gameId);
    if (!created) return false;
    if (!isContextStillValid(target)) return false;
    navigateToVoiceStage(spaceId, target.channelId);
    return true;
  };

  const handleJoinExisting = (room: ChannelGameRoom) => {
    const spaceId = isContextStillValid(target);
    if (!spaceId) return;
    useGameStore.getState().joinRoom({
      gameId: room.gameId,
      version: room.version,
      roomId: room.roomId,
      features: room.features,
    });
    navigateToVoiceStage(spaceId, target.channelId);
  };

  return (
    <Modal isOpen onClose={closeModal} maxWidth="max-w-2xl" mobileStyle="sheet">
      <GamesDialog
        onClose={closeModal}
        onCreateAndJoin={handleCreateAndJoin}
        onJoinExisting={handleJoinExisting}
      />
    </Modal>
  );
}

interface GamesDialogProps {
  onClose: () => void;
  onCreateAndJoin: (gameId: string) => Promise<boolean>;
  onJoinExisting: (room: ChannelGameRoom) => void;
}

function GamesDialog({ onClose, onCreateAndJoin, onJoinExisting }: GamesDialogProps) {
  const { t } = useTranslation(['voice', 'common']);
  const availableGames = useGameStore((s) => s.availableGames);
  const channelRooms = useGameStore((s) => s.channelRooms);
  const joinedRoom = useGameStore((s) => s.joinedRoom);

  const [selectedGameId, setSelectedGameId] = useState<string | null>(null);
  const [creating, setCreating] = useState(false);
  const [errorMessage, setErrorMessage] = useState<string | null>(null);

  const titleId = useId();
  const ref = useRef<HTMLDivElement>(null);

  useEffect(() => {
    const previous = document.activeElement instanceof HTMLElement ? document.activeElement : null;
    ref.current?.querySelector<HTMLButtonElement>('button:not(:disabled)')?.focus();
    return () => {
      if (previous?.isConnected) previous.focus();
    };
  }, []);

  const selectedGame = selectedGameId
    ? availableGames.find((g) => g.id === selectedGameId) ?? null
    : null;
  const selectedRooms = selectedGame
    ? channelRooms.filter((r) => r.gameId === selectedGame.id)
    : [];

  const handleKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    if (event.key === 'Escape') {
      event.preventDefault();
      event.stopPropagation();
      onClose();
      return;
    }
    if (event.key !== 'Tab') return;
    const buttons = ref.current?.querySelectorAll<HTMLButtonElement>('button:not(:disabled)');
    const first = buttons?.[0];
    const last = buttons?.[buttons.length - 1];
    if (event.shiftKey && document.activeElement === first && last) {
      event.preventDefault();
      last.focus();
    } else if (!event.shiftKey && document.activeElement === last && first) {
      event.preventDefault();
      first.focus();
    }
  };

  const startNewRoom = async (gameId: string) => {
    if (creating) return;
    setCreating(true);
    setErrorMessage(null);
    try {
      const ok = await onCreateAndJoin(gameId);
      if (!ok) {
        setErrorMessage(t('voice:games.createFailed'));
      }
    } catch {
      setErrorMessage(t('voice:games.createFailed'));
    } finally {
      setCreating(false);
    }
  };

  const handleSelectGame = (game: AvailableGameInfo) => {
    setErrorMessage(null);
    const activeRooms = channelRooms.filter((r) => r.gameId === game.id);
    if (activeRooms.length > 0) {
      setSelectedGameId(game.id);
      return;
    }
    void startNewRoom(game.id);
  };

  return (
    <div
      ref={ref}
      role="dialog"
      aria-modal="true"
      aria-labelledby={titleId}
      onKeyDown={handleKeyDown}
    >
      {/* Header */}
      <div className="flex items-center justify-between gap-3 mb-2">
        <div className="flex items-center gap-2 min-w-0">
          {selectedGame && (
            <button
              type="button"
              onClick={() => {
                setSelectedGameId(null);
                setErrorMessage(null);
              }}
              aria-label={t('common:actions.back')}
              className="w-8 h-8 touch:w-10 touch:h-10 shrink-0 rounded-full flex items-center justify-center text-txt-secondary hover:text-txt-primary hover:bg-interactive-hover transition-colors focus-visible:ring-2 focus-visible:ring-accent-primary"
            >
              <svg width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
                <path d="M15 18l-6-6 6-6" />
              </svg>
            </button>
          )}
          <h2 id={titleId} className="text-xl font-semibold text-txt-primary truncate">
            {selectedGame ? selectedGame.name : t('voice:games.title')}
          </h2>
        </div>
        <button
          type="button"
          onClick={onClose}
          aria-label={t('common:actions.close')}
          className="w-9 h-9 touch:w-10 touch:h-10 shrink-0 rounded-full flex items-center justify-center text-txt-tertiary hover:text-txt-primary hover:bg-interactive-hover transition-colors focus-visible:ring-2 focus-visible:ring-accent-primary"
        >
          <svg width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" aria-hidden="true">
            <path d="M18 6L6 18M6 6l12 12" />
          </svg>
        </button>
      </div>

      {errorMessage && (
        <div
          role="alert"
          className="mb-3 px-3 py-2 rounded-lg bg-accent-rose/15 text-txt-danger text-xs font-medium"
        >
          {errorMessage}
        </div>
      )}

      {/* Room selector view when chosen game already has active rooms */}
      {selectedGame ? (
        <div className="space-y-4">
          <p className="text-sm text-txt-secondary">{t('voice:games.activeRoomsTitle')}</p>

          <ul className="space-y-2 max-h-72 overflow-y-auto scrollbar-thin pr-0.5">
            {selectedRooms.map((room) => {
              const isJoined =
                joinedRoom?.gameId === room.gameId && joinedRoom?.roomId === room.roomId;
              return (
                <li
                  key={room.roomId}
                  className="glass rounded-xl p-3 flex items-center justify-between gap-3"
                >
                  <div className="min-w-0 flex-1">
                    <div className="flex items-center gap-2 min-w-0">
                      <span className="text-sm font-semibold text-txt-primary truncate">
                        {room.hostName ??
                          t('voice:games.roomFallbackName', { id: room.roomId.slice(0, 6) })}
                      </span>
                      <span className="glass-pill px-2 py-0.5 rounded-full text-[11px] font-medium text-txt-secondary shrink-0">
                        {t(PHASE_KEYS[room.phase])}
                      </span>
                    </div>
                    <p className="text-xs text-txt-tertiary mt-0.5">
                      {t('voice:games.playerCount', {
                        current: room.playerCount,
                        max: room.maxPlayers,
                      })}
                    </p>
                  </div>
                  <button
                    type="button"
                    disabled={creating}
                    onClick={() => onJoinExisting(room)}
                    className="shrink-0 px-3.5 py-2 touch:min-h-10 rounded-lg bg-accent-primary hover:bg-accent-primary-hover text-white text-xs font-semibold transition-colors disabled:opacity-50 focus-visible:ring-2 focus-visible:ring-accent-primary"
                  >
                    {isJoined ? t('voice:games.returnToGame') : t('voice:games.joinRoom')}
                  </button>
                </li>
              );
            })}
          </ul>

          <div className="pt-1 flex justify-end">
            <button
              type="button"
              disabled={creating}
              onClick={() => {
                void startNewRoom(selectedGame.id);
              }}
              className="w-auto px-4 py-2.5 touch:min-h-10 rounded-xl bg-accent-primary hover:bg-accent-primary-hover text-white text-sm font-semibold transition-colors disabled:opacity-50 focus-visible:ring-2 focus-visible:ring-accent-primary"
            >
              {creating ? t('voice:games.creatingRoom') : t('voice:games.createNewRoom')}
            </button>
          </div>
        </div>
      ) : availableGames.length === 0 ? (
        /* Clean empty state */
        <div className="py-10 px-4 text-center flex flex-col items-center gap-2.5">
          <div className="w-12 h-12 rounded-2xl glass flex items-center justify-center text-txt-tertiary">
            <svg width="24" height="24" viewBox="0 0 24 24" fill="currentColor" aria-hidden="true">
              <path d="M7 5h10c2 0 3.5 1.5 4 4l1 7c.4 3-2.5 4.2-4.3 2.4L15 16H9l-2.7 2.4C4.5 20.2 1.6 19 2 16l1-7c.5-2.5 2-4 4-4ZM7 8v3H4v2h3v3h2v-3h3v-2H9V8H7Zm9 1a1.5 1.5 0 1 0 0 3 1.5 1.5 0 0 0 0-3Zm3 4a1.5 1.5 0 1 0 0 3 1.5 1.5 0 0 0 0-3Z" />
            </svg>
          </div>
          <p className="text-sm font-semibold text-txt-primary">
            {t('voice:games.emptyTitle')}
          </p>
          <p className="text-xs text-txt-secondary max-w-sm leading-relaxed">
            {t('voice:games.emptyHint')}
          </p>
        </div>
      ) : (
        /* Rich game cards grid */
        <>
          <p className="text-sm text-txt-secondary mb-4">{t('voice:games.chooseGame')}</p>
          <ul className="grid grid-cols-[repeat(auto-fill,minmax(220px,1fr))] gap-3 max-h-[calc(var(--app-vh)*60)] overflow-y-auto scrollbar-thin p-0.5">
            {availableGames.map((game) => {
              const roomCount = channelRooms.filter((r) => r.gameId === game.id).length;
              return (
                <li key={game.id}>
                  <GamePickerCard
                    game={game}
                    activeRoomCount={roomCount}
                    disabled={creating}
                    onSelect={() => handleSelectGame(game)}
                  />
                </li>
              );
            })}
          </ul>
        </>
      )}
    </div>
  );
}

interface GamePickerCardProps {
  game: AvailableGameInfo;
  activeRoomCount: number;
  disabled: boolean;
  onSelect: () => void;
}

function GamePickerCard({ game, activeRoomCount, disabled, onSelect }: GamePickerCardProps) {
  const { t } = useTranslation('voice');
  const [coverFailed, setCoverFailed] = useState(false);
  const [iconFailed, setIconFailed] = useState(false);

  const playerLabel =
    game.minPlayers === game.maxPlayers
      ? t('games.playerCountExact', { count: game.minPlayers })
      : t('games.playerRange', { min: game.minPlayers, max: game.maxPlayers });

  return (
    <button
      type="button"
      disabled={disabled}
      onClick={onSelect}
      className="group relative w-full text-left rounded-xl overflow-hidden bg-surface-channel border border-tint/[0.08] hover:border-accent-primary/70 transition-all duration-200 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent-primary disabled:opacity-50 flex flex-col"
    >
      {/* Cover banner */}
      <div className="relative h-28 w-full bg-surface-base overflow-hidden">
        {!coverFailed && (
          <img
            src={game.coverUrl}
            alt=""
            aria-hidden="true"
            onError={() => setCoverFailed(true)}
            className="w-full h-full object-cover opacity-75 group-hover:scale-105 transition-transform duration-300"
          />
        )}
        <div
          aria-hidden="true"
          className="absolute inset-0 bg-gradient-to-t from-surface-channel via-surface-channel/35 to-transparent"
        />

        {/* Top pills: player range & live rooms */}
        <div className="absolute top-2.5 inset-x-2.5 flex items-center justify-between gap-2">
          <span className="glass-pill px-2 py-0.5 rounded-full text-[11px] font-medium text-txt-primary">
            {playerLabel}
          </span>
          {activeRoomCount > 0 && (
            <span className="glass-pill inline-flex items-center gap-1.5 px-2 py-0.5 rounded-full text-[11px] font-semibold text-accent-mint">
              <span className="w-1.5 h-1.5 rounded-full bg-accent-mint" aria-hidden="true" />
              {t('games.activeRoomsCount', { count: activeRoomCount })}
            </span>
          )}
        </div>
      </div>

      {/* Card body */}
      <div className="p-3 pt-2 flex items-start gap-2.5">
        <div className="w-10 h-10 -mt-5 relative z-10 rounded-xl glass flex items-center justify-center shrink-0 overflow-hidden shadow-elevation-low">
          {!iconFailed ? (
            <img
              src={game.iconUrl}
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
          <p className="text-sm font-semibold text-txt-primary truncate group-hover:text-accent-primary transition-colors">
            {game.name}
          </p>
          <p className="text-xs text-txt-secondary line-clamp-2 mt-0.5 leading-snug">
            {game.description}
          </p>
        </div>
      </div>
    </button>
  );
}
