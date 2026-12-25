import { useTranslation } from 'react-i18next';
import { useVoiceStore } from '../../stores/voiceStore';
import { Avatar } from '../ui/Avatar';
import { BotBadge } from '../ui/BotBadge';
import { GamepadIcon } from '../ui/GamepadIcon';
import { countWork } from '../../utils/gamePerf';

export interface VoiceUserRowProps {
  userId: string;
  displayName: string;
  avatar: string | null;
  avatarColor?: string;
  /** A bot account: its name carries the bot badge, as in the member list and messages. */
  isBot?: boolean;
  isMuted?: boolean;
  isDeafened?: boolean;
  isCameraOn?: boolean;
  isUnwatchedCamera?: boolean;
  isScreenSharing?: boolean;
  /** Name of the call's game whose room this participant is in. */
  gameName?: string;
  isServerMuted?: boolean;
  isServerDeafened?: boolean;
  isPermissionMuted?: boolean;
  isLocallyMuted?: boolean;
  /** The row belongs to the call this client is in, so it can show when the person speaks. */
  showsSpeaking?: boolean;
  connectionWarning?: string | null;
  size?: 'compact' | 'default';
  className?: string;
}

export function VoiceUserRow({
  userId,
  displayName,
  avatar,
  avatarColor,
  isBot = false,
  isMuted,
  isDeafened,
  isCameraOn,
  isUnwatchedCamera,
  isScreenSharing,
  gameName,
  isServerMuted,
  isServerDeafened,
  isPermissionMuted,
  isLocallyMuted,
  showsSpeaking = false,
  connectionWarning,
  size = 'default',
  className = '',
}: VoiceUserRowProps) {
  countWork('render VoiceUserRow');
  const { t } = useTranslation(['voice', 'common']);
  const avatarSize = size === 'compact' ? 20 : 24;

  // Mic icon priority: server muted/deafened/permission muted (amber) > self-muted (danger)
  const showServerMicIcon = isServerMuted || isServerDeafened || isPermissionMuted;
  const showSelfMicIcon = !showServerMicIcon && isMuted;

  // Deafen icon priority: server deafened (amber) > self-deafened (danger)
  const showServerDeafIcon = isServerDeafened;
  const showSelfDeafIcon = !isServerDeafened && isDeafened;
  // Read here, so that somebody speaking draws their row and not the whole channel list.
  const isSpeaking = useVoiceStore((s) => showsSpeaking && s.speakingUserIds.has(userId));
  const showSpeaking = isSpeaking && !showServerMicIcon && !isMuted && !isDeafened;

  return (
    <div className={`flex items-center gap-2 ${className}`}>
      <Avatar
        src={avatar}
        name={displayName}
        size={avatarSize}
        userId={userId}
        avatarColor={avatarColor}
        className={showSpeaking ? 'rounded-full ring-2 ring-status-online' : ''}
      />
      <span className="flex items-center gap-1.5 flex-1 min-w-0">
        <span className="text-[13px] text-txt-secondary truncate min-w-0">
          {displayName}
        </span>
        {isBot && <BotBadge className="shrink-0" />}
      </span>
      {/* Status badges */}
      <div className="flex items-center gap-1 flex-shrink-0">
        {connectionWarning && (
          <span
            className="w-4 h-4 rounded-full bg-status-idle/15 text-status-idle flex items-center justify-center"
            title={connectionWarning}
            aria-label={connectionWarning}
          >
            <svg width="11" height="11" viewBox="0 0 24 24" fill="currentColor" aria-hidden="true">
              <path d="M12 2 1 21h22L12 2Zm1 16h-2v-2h2v2Zm0-4h-2v-4h2v4Z" />
            </svg>
          </span>
        )}
        {/* Server muted / space deafened / permission muted — amber mic with slash */}
        {showServerMicIcon && (
          <span
            title={
              isPermissionMuted
                ? t('voice:badges.mutedNoPermission')
                : isServerMuted
                  ? t('voice:badges.spaceMuted')
                  : t('voice:badges.mutedSpaceDeafened')
            }
          >
            <svg width="14" height="14" viewBox="0 0 24 24" fill="currentColor" className="text-accent-amber">
              <path d="M12 14c1.66 0 3-1.34 3-3V5c0-1.66-1.34-3-3-3S9 3.34 9 5v6c0 1.66 1.34 3 3 3z" />
              <path d="M17 11c0 2.76-2.24 5-5 5s-5-2.24-5-5H5c0 3.53 2.61 6.43 6 6.92V21h2v-3.08c3.39-.49 6-3.39 6-6.92h-2z" />
              <line x1="3" y1="3" x2="21" y2="21" stroke="currentColor" strokeWidth="2.5" strokeLinecap="round" />
            </svg>
          </span>
        )}
        {/* Server deafened — amber headphone with slash */}
        {showServerDeafIcon && (
          <span title={t('voice:badges.spaceDeafened')}>
            <svg width="14" height="14" viewBox="0 0 24 24" fill="currentColor" className="text-accent-amber">
              <path d="M12 3c-4.97 0-9 4.03-9 9v7c0 1.1.9 2 2 2h2v-7H5v-2c0-3.87 3.13-7 7-7s7 3.13 7 7v2h-2v7h2c1.1 0 2-.9 2-2v-7c0-4.97-4.03-9-9-9z" />
              <line x1="3" y1="3" x2="21" y2="21" stroke="currentColor" strokeWidth="2.5" strokeLinecap="round" />
            </svg>
          </span>
        )}
        {/* Self-muted — danger mic with slash */}
        {showSelfMicIcon && (
          <svg width="14" height="14" viewBox="0 0 24 24" fill="currentColor" className="text-txt-danger">
            <path d="M12 14c1.66 0 3-1.34 3-3V5c0-1.66-1.34-3-3-3S9 3.34 9 5v6c0 1.66 1.34 3 3 3z" />
            <path d="M17 11c0 2.76-2.24 5-5 5s-5-2.24-5-5H5c0 3.53 2.61 6.43 6 6.92V21h2v-3.08c3.39-.49 6-3.39 6-6.92h-2z" />
            <line x1="3" y1="3" x2="21" y2="21" stroke="currentColor" strokeWidth="2.5" strokeLinecap="round" />
          </svg>
        )}
        {/* Self-deafened — danger headphone with slash */}
        {showSelfDeafIcon && (
          <svg width="14" height="14" viewBox="0 0 24 24" fill="currentColor" className="text-txt-danger">
            <path d="M12 3c-4.97 0-9 4.03-9 9v7c0 1.1.9 2 2 2h2v-7H5v-2c0-3.87 3.13-7 7-7s7 3.13 7 7v2h-2v7h2c1.1 0 2-.9 2-2v-7c0-4.97-4.03-9-9-9z" />
            <line x1="3" y1="3" x2="21" y2="21" stroke="currentColor" strokeWidth="2.5" strokeLinecap="round" />
          </svg>
        )}
        {/* Camera active */}
        {isCameraOn && (
          <svg width="14" height="14" viewBox="0 0 24 24" fill="currentColor" className="text-txt-tertiary">
            <path d="M17 10.5V7c0-.55-.45-1-1-1H4c-.55 0-1 .45-1 1v10c0 .55.45 1 1 1h12c.55 0 1-.45 1-1v-3.5l4 4v-11l-4 4z" />
            {isUnwatchedCamera && (
              <line x1="1" y1="1" x2="23" y2="23" stroke="currentColor" strokeWidth="2.5" strokeLinecap="round" />
            )}
          </svg>
        )}
        {/* In a game room: same shape as LIVE, so the two sit side by side */}
        {gameName && (
          <span
            role="img"
            className="bg-accent-primary text-white px-1 h-[14px] rounded flex items-center"
            title={t('voice:badges.inGame', { game: gameName })}
            aria-label={t('voice:badges.inGame', { game: gameName })}
          >
            <GamepadIcon size={12} />
          </span>
        )}
        {/* Screen sharing LIVE badge */}
        {isScreenSharing && (
          <span className="bg-accent-rose text-white text-[9px] font-bold px-1 rounded leading-[14px]">{t('voice:badges.live')}</span>
        )}
        {/* Locally muted — volume X icon */}
        {isLocallyMuted && (
          <span title={t('voice:badges.locallyMuted')}>
            <svg width="14" height="14" viewBox="0 0 24 24" fill="currentColor" className="text-txt-tertiary">
              <path d="M3 9v6h4l5 5V4L7 9H3z" />
              <line x1="17" y1="7" x2="23" y2="13" stroke="currentColor" strokeWidth="2.5" strokeLinecap="round" />
              <line x1="23" y1="7" x2="17" y2="13" stroke="currentColor" strokeWidth="2.5" strokeLinecap="round" />
            </svg>
          </span>
        )}
      </div>
    </div>
  );
}
