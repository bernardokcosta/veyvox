import { useTranslation } from 'react-i18next';
import { useNavigate } from 'react-router-dom';
import { useAuthStore } from '../../stores/authStore';
import { useGameStore } from '../../stores/gameStore';
import { useSpaceStore } from '../../stores/spaceStore';
import { useVoiceStore } from '../../stores/voiceStore';
import { hasPermissionBit, PermissionBits } from '../../utils/permissions';
import { joinVoiceGame } from '../../utils/joinVoiceGame';
import { GamepadIcon } from './GamepadIcon';

interface ProfileVoiceGameProps {
  userId: string;
  /** Closes the profile the action was taken from. */
  onAction: () => void;
}

/**
 * The game room a profile's user is in, with the way into it. Nothing for the
 * signed-in user, or for someone in no game room this client can see.
 */
export function ProfileVoiceGame({ userId, onAction }: ProfileVoiceGameProps) {
  const { t } = useTranslation('voice');
  const navigate = useNavigate();
  const isYou = useAuthStore((s) => s.user?.id === userId);
  const game = useVoiceStore((s) => s.voiceUserStates.get(userId)?.game);
  const channelId = useVoiceStore((s) => {
    // An inconsistent snapshot with several seats must not select a room.
    const seats = [...s.voiceUsers].filter(([, ids]) => ids.includes(userId));
    return seats.length === 1 ? seats[0]![0] : null;
  });
  const canConnect = useSpaceStore((s) => channelId !== null
    && hasPermissionBit(s.channelPermissions?.get(channelId), PermissionBits.CONNECT));
  const isInRoom = useGameStore((s) => s.target?.channelId === channelId
    && s.joinedRoom?.gameId === game?.gameId && s.joinedRoom?.roomId === game?.roomId);

  if (isYou || !game || !channelId) return null;

  const label = isInRoom ? t('games.returnToGame') : t('games.joinRoom');

  return (
    <div className="mt-3">
      <div className="flex items-center gap-1.5 text-[13px] text-txt-secondary">
        <GamepadIcon size={16} className="shrink-0 text-accent-primary" />
        <span className="truncate">{t('badges.inGame', { game: game.name })}</span>
      </div>
      <button
        type="button"
        onClick={() => {
          onAction();
          joinVoiceGame(channelId, game, navigate);
        }}
        disabled={!canConnect}
        title={canConnect ? undefined : t('connectLocked')}
        className="w-full mt-2 py-2 touch:min-h-10 rounded-lg text-[13px] font-semibold text-white bg-accent-primary hover:bg-accent-primary/80 disabled:cursor-not-allowed disabled:opacity-50 transition-colors"
      >
        {label}
      </button>
    </div>
  );
}
