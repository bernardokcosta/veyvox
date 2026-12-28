import type { ReactNode } from 'react';
import { useTranslation } from 'react-i18next';
import { useVoiceStore } from '../../stores/voiceStore';
import { VOICE_CHROME_ATTR, VOICE_CHROME_IDLE, VOICE_CHROME_SHOWN } from '../../hooks/usePointerReveal';
import { MemberListToggleButton } from './MemberListToggleButton';
import { TransferIndicator } from './TransferIndicator';
import { VoiceLayoutButton } from '../voice/VoiceLayoutButton';
import { VoiceChatToggleButton } from './VoiceChatToggleButton';

/**
 * The call header's classes, in both of its shapes.
 *
 * A row above the call reserves its own height: docked, and in fullscreen on
 * macOS, where it sits under the band macOS keeps for its menu bar instead of
 * covering the tiles (see useMacFullscreenInset). `floating` is the fullscreen
 * band over the video column, so it must not reserve height and must not
 * swallow clicks: the band is `pointer-events-none` and only the action
 * buttons inside it opt back in. Visibility is driven by `revealed` rather
 * than `group-hover`, because the group fills the viewport in fullscreen and
 * would hold hover forever. `focus-within` keeps it reachable by keyboard,
 * and pointers that cannot hover keep it up permanently.
 */
function headerClassName(floating: boolean, revealed: boolean): string {
  const base = 'h-12 px-5 flex items-center justify-between bg-surface-base transition-opacity duration-300';
  if (!floating) return `${base} border-b border-border-hard flex-shrink-0`;
  return `${base} pointer-events-none absolute inset-x-0 top-0 z-30 border-b border-tint/5 bg-gradient-to-b from-black/90 via-black/70 to-transparent ${revealed ? VOICE_CHROME_SHOWN : VOICE_CHROME_IDLE}`;
}

interface CallHeaderProps {
  icon: ReactNode;
  title: string;
  /** "3 in call" / "3 participants", shown once connected. */
  countLabel: string;
  floating: boolean;
  revealed: boolean;
}

/** Header of a joined voice channel or DM call: name, connection state and the panel toggles. */
export function CallHeader({ icon, title, countLabel, floating, revealed }: CallHeaderProps) {
  const { t } = useTranslation(['spaces', 'voice']);
  const isCallConnected = useVoiceStore((s) => s.isCallConnected);
  const connectionError = useVoiceStore((s) => s.connectionError);
  const isReconnecting = useVoiceStore((s) => s.voiceConnectionStatus === 'reconnecting');
  return (
    <div
      data-testid="voice-header-overlay"
      className={headerClassName(floating, revealed)}
      {...(floating ? { [VOICE_CHROME_ATTR]: '' } : {})}
    >
      <div className="flex items-center gap-[10px] min-w-0">
        {icon}
        <span className="font-bold text-[15px] tracking-[-0.02em] text-txt-primary truncate">{title}</span>
        {isReconnecting ? (
          <span className="text-xs text-status-idle font-medium ml-2 whitespace-nowrap">{t('voice:status.reconnecting')}</span>
        ) : connectionError ? (
          <span className="text-xs text-txt-danger font-medium ml-2 whitespace-nowrap">{t('main.voice.connectionFailed')}</span>
        ) : isCallConnected ? (
          <>
            <span className="text-xs text-status-online font-medium ml-2 whitespace-nowrap">{t('main.voice.connected')}</span>
            <span className="text-xs text-txt-tertiary ml-1 whitespace-nowrap">{countLabel}</span>
          </>
        ) : (
          <span className="text-xs text-status-idle font-medium ml-2 whitespace-nowrap">{t('main.voice.connecting')}</span>
        )}
      </div>
      <div className={`flex items-center gap-1 flex-shrink-0 ${floating ? 'pointer-events-auto' : ''}`}>
        <VoiceLayoutButton />
        <TransferIndicator />
        <VoiceChatToggleButton />
        <MemberListToggleButton />
      </div>
    </div>
  );
}
