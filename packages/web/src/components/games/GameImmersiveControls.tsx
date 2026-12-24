import type { ReactNode } from 'react';
import { useTranslation } from 'react-i18next';
import { useGameStore } from '../../stores/gameStore';
import { useVoiceStore } from '../../stores/voiceStore';
import { toggleMuteFromControl } from '../../utils/voiceActions';
import { useGamePresentationStore } from './gamePresentation';

function Control({ label, onClick, pressed, className, children }: {
  label: string;
  onClick: () => void;
  pressed?: boolean;
  className: string;
  children: ReactNode;
}) {
  return (
    <button
      type="button"
      aria-label={label}
      aria-pressed={pressed}
      onClick={onClick}
      className={`w-10 h-10 rounded-full flex items-center justify-center ${className}`}
    >
      <svg className="w-5 h-5" fill="none" viewBox="0 0 24 24" stroke="currentColor" strokeWidth={1.75} strokeLinecap="round" strokeLinejoin="round">
        {children}
      </svg>
    </button>
  );
}

/**
 * What stays within reach while a game has the whole phone screen: the
 * microphone, the call's own controls, and the way out of the game. Drawn by
 * Veyvox over the game, so no game can leave them out.
 */
export function GameImmersiveControls() {
  const { t } = useTranslation(['voice']);
  const isMuted = useVoiceStore((s) => s.isMuted);
  return (
    <div
      className="absolute left-1/2 -translate-x-1/2 z-10 flex gap-1 rounded-full bg-black/40 text-white opacity-80"
      style={{ top: 'calc(0.25rem + var(--safe-top))' }}
    >
      <Control
        label={t(isMuted ? 'voice:controls.unmute' : 'voice:controls.mute')}
        onClick={toggleMuteFromControl}
        className={isMuted ? 'text-accent-rose' : ''}
      >
        <path d="M12 18.75a6 6 0 006-6v-1.5m-6 7.5a6 6 0 01-6-6v-1.5m6 7.5v3.75m-3.75 0h7.5M12 15.75a3 3 0 01-3-3V4.5a3 3 0 116 0v8.25a3 3 0 01-3 3z" />
        {isMuted && <path d="M3 3l18 18" />}
      </Control>
      <Control
        label={t('voice:games.showCallControls')}
        onClick={() => useGamePresentationStore.getState().suspend(true)}
        className=""
      >
        <path d="M9 9V4.5M9 9H4.5M9 9L3.75 3.75M9 15v4.5M9 15H4.5M9 15l-5.25 5.25M15 9h4.5M15 9V4.5M15 9l5.25-5.25M15 15h4.5M15 15v4.5m0-4.5l5.25 5.25" />
      </Control>
      <Control
        label={t('voice:games.leaveRoom')}
        onClick={() => {
          const { target, leaveRoom, loadChannelRooms } = useGameStore.getState();
          leaveRoom();
          if (target) void loadChannelRooms(target.channelId);
        }}
        className=""
      >
        <path d="M6 18L18 6M6 6l12 12" />
      </Control>
    </div>
  );
}
