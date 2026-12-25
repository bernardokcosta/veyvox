import React, { useRef, useEffect, useState, useCallback } from 'react';
import { useTranslation } from 'react-i18next';
import { ProfileAvatar } from '../ui/ProfileAvatar';
import { useVoiceStore } from '../../stores/voiceStore';
import { useContextMenuStore, type ContextMenuItem } from '../../stores/contextMenuStore';
import { buildParticipantMenuItems } from './voiceMenuItems';
import { VoiceStatusBadges, useVoiceStatusBadges } from './VoiceStatusBadges';
import { useVoiceParticipantMeta } from '../../hooks/useVoiceParticipantMeta';
import type { UserTile } from '../../hooks/useLiveKit';
import { BotBadge } from '../ui/BotBadge';
import { countWork } from '../../utils/gamePerf';

interface VoiceUserProps {
  tile: UserTile;
  large?: boolean;
  /** No motion: a game is running beside the tile, and moving pixels would take frames from it. */
  still?: boolean;
  fullscreenChrome?: string;
  /** Offered at the top of the tile's context menu by a layout that can move it. */
  layoutMenuItem?: ContextMenuItem;
}

export function VoiceUser({ tile, large, still = false, fullscreenChrome, layoutMenuItem }: VoiceUserProps) {
  countWork('render VoiceUser');
  const { t } = useTranslation(['voice', 'common']);
  const videoRef = useRef<HTMLVideoElement>(null);

  const { participant } = tile;
  const currentVoiceChannelId = useVoiceStore((s) => s.currentVoiceChannelId);
  const detectedSpeaking = useVoiceStore((s) => s.speakingParticipantIds.has(participant.identity));
  const badges = useVoiceStatusBadges(participant);
  const isSpeaking = detectedSpeaking && !badges.muted && !participant.isDeafened;

  const openContextMenu = useContextMenuStore((s) => s.open);

  const [, forceUpdate] = useState(0);

  const isLocal = participant.isLocal;
  const avatarUserId = participant.userId;
  const { displayName, avatar, user } = useVoiceParticipantMeta(participant);

  // --- VIDEO & UI ---

  const activeVideoTrack = tile.videoTrack;
  const hasVideo = activeVideoTrack !== null;

  // Force re-render when tracks end/mute
  useEffect(() => {
    if (!tile.videoTrack) return;
    const onEnded = () => forceUpdate((n) => n + 1);
    tile.videoTrack.addEventListener('ended', onEnded);
    return () => tile.videoTrack?.removeEventListener('ended', onEnded);
  }, [tile.videoTrack]);

  // Attach Video — use LiveKit's track.attach() to register the element
  // with the adaptive stream observer (enables SFU layer switching by viewport size)
  useEffect(() => {
    const videoEl = videoRef.current;
    if (!videoEl) return;
    const lkTrack = tile.lkVideoTrack;
    if (lkTrack) {
      lkTrack.attach(videoEl);
      return () => { lkTrack.detach(videoEl); };
    } else {
      videoEl.srcObject = null;
    }
  }, [tile.lkVideoTrack]);

  // Context Menu
  const handleContextMenu = useCallback(
    (e: React.MouseEvent) => {
      const participantItems = !isLocal && currentVoiceChannelId
        ? buildParticipantMenuItems(participant.userId, currentVoiceChannelId)
        : [];
      const items: ContextMenuItem[] = [
        ...(layoutMenuItem ? [layoutMenuItem] : []),
        ...(layoutMenuItem && participantItems.length > 0 ? [{ key: 'layout-sep', type: 'separator' } as const] : []),
        ...participantItems,
      ];
      if (items.length === 0) return;
      e.preventDefault();
      e.stopPropagation();
      openContextMenu({ x: e.clientX, y: e.clientY }, items);
    },
    [isLocal, currentVoiceChannelId, participant.userId, openContextMenu, layoutMenuItem],
  );

  return (
    <div
      data-context-menu
      className={`relative overflow-hidden flex items-center justify-center group h-full w-full ${
        fullscreenChrome ? 'bg-black' : `bg-surface-base rounded-xl ${isSpeaking
          ? 'ring-[3px] ring-status-online shadow-[0_0_12px_rgba(134,239,172,0.25)]'
          : 'ring-1 ring-tint/[0.06] hover:ring-tint/10'}`
      }`}
      onContextMenu={handleContextMenu}
    >
      {hasVideo ? (
        <video
          ref={videoRef}
          autoPlay
          playsInline
          // Camera tiles are video-only and always muted: all voice audio
          // flows through GlobalAudioRenderer's Web Audio pipeline. An
          // unmuted element registers an OS media session attributed to this
          // app ("Backspace Fork"), which media detection would otherwise
          // report as music the user is listening to.
          muted
          className={`w-full h-full ${large ? 'object-contain bg-black' : 'object-cover'}`}
        />
      ) : (
        <div className={`w-full h-full flex flex-col items-center justify-center gap-3 ${fullscreenChrome ? 'bg-black' : 'bg-surface-channel'}`}>
          <div className="relative flex">
            <ProfileAvatar
              src={avatar}
              name={displayName}
              size={large ? 100 : 64}
              userId={avatarUserId}
              user={user ?? undefined}
            />
            {isSpeaking && (
              <div className={`absolute -inset-1.5 rounded-full ring-[3px] ring-status-online ${still ? '' : 'animate-pulse'}`} />
            )}
          </div>
        </div>
      )}

      <div className={`absolute bottom-0 left-0 right-0 px-3 py-2 bg-gradient-to-t from-black/70 via-black/30 to-transparent ${fullscreenChrome ? `pointer-events-none transition-opacity ${fullscreenChrome}` : ''}`}>
        <div className="flex items-center justify-between">
          <div className="flex items-center gap-1.5 min-w-0">
            <span
              className={`font-semibold text-white truncate ${large ? 'text-base' : 'text-[13px]'}`}
            >
              {displayName}
            </span>
            {user?.isBot && <BotBadge className="shrink-0" />}
            {isLocal && (
              <span className="text-[10px] text-white/40 font-medium">
                {t('voice:badges.you')}
              </span>
            )}
          </div>
          <div className="flex items-center gap-1 flex-shrink-0">
            <VoiceStatusBadges badges={badges} />
          </div>
        </div>
      </div>
    </div>
  );
}
