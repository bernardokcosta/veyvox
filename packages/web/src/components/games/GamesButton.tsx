import { useTranslation } from 'react-i18next';
import { useGameStore } from '../../stores/gameStore';
import { useVoiceStore } from '../../stores/voiceStore';
import { useUIStore } from '../../stores/uiStore';

export function GamesButton({
  className = 'w-10 h-10 rounded-full flex items-center justify-center bg-surface-channel text-txt-secondary hover:text-txt-primary',
}: {
  className?: string;
}) {
  const { t } = useTranslation('voice');
  const supported = useGameStore((s) => s.supported);
  const target = useGameStore((s) => s.target);
  const connected = useGameStore((s) => s.connected);
  const hasActiveRooms = useGameStore((s) => s.channelRooms.length > 0 || s.joinedRoom !== null);
  const channelId = useVoiceStore((s) => s.currentVoiceChannelId);
  const open = useUIStore((s) => s.activeModal === 'games');

  if (!supported || !target || target.channelId !== channelId) return null;

  return (
    <button
      type="button"
      className={`${className} relative disabled:opacity-40 focus-visible:ring-2 focus-visible:ring-accent-primary`}
      disabled={!connected}
      title={t('games.title')}
      aria-label={t('games.title')}
      aria-haspopup="dialog"
      aria-expanded={open}
      onClick={() => {
        const current = useGameStore.getState();
        if (
          current.supported &&
          current.connected &&
          current.target?.channelId === useVoiceStore.getState().currentVoiceChannelId
        ) {
          useUIStore.getState().openModal('games', { ...current.target });
        }
      }}
    >
      <svg width="22" height="22" viewBox="0 0 24 24" fill="currentColor" aria-hidden="true">
        <path d="M7 5h10c2 0 3.5 1.5 4 4l1 7c.4 3-2.5 4.2-4.3 2.4L15 16H9l-2.7 2.4C4.5 20.2 1.6 19 2 16l1-7c.5-2.5 2-4 4-4ZM7 8v3H4v2h3v3h2v-3h3v-2H9V8H7Zm9 1a1.5 1.5 0 1 0 0 3 1.5 1.5 0 0 0 0-3Zm3 4a1.5 1.5 0 1 0 0 3 1.5 1.5 0 0 0 0-3Z" />
      </svg>
      {hasActiveRooms && (
        <span className="absolute right-0 top-0 w-2 h-2 rounded-full bg-accent-mint" />
      )}
    </button>
  );
}
