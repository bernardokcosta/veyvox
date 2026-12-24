import React, { useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { useFormatters } from '../../i18n/formatters';
import { useNavigate } from 'react-router-dom';
import type { User } from '@veyvox/shared';
import { Avatar } from '../ui/Avatar';
import { Username } from '../ui/Username';
import { BotBadge } from './BotBadge';
import { ProfileBio } from './ProfileBio';
import { useSpaceStore } from '../../stores/spaceStore';
import { useVoiceStore } from '../../stores/voiceStore';
import { hasPermissionBit, PermissionBits } from '../../utils/permissions';
import { watchUserScreen, stopWatchingUserScreen } from '../../utils/watchStream';
import { api } from '../../api/client';
import { useAuthStore } from '../../stores/authStore';
import { openDirectMessage } from '../../utils/openDirectMessage';
import { describeError } from '../../i18n/errors';
import { useUIStore, type ProfileMemberContext } from '../../stores/uiStore';
import { getAvatarGradient, adjustColor, mutedGradient } from '../../utils/gradients';
import { userDisplayName } from '../../utils/identity';
import { uploadUrl } from '../../utils/assetUrls';
import { useCanonicalUserView } from '../../utils/userViewLookup';
import { replaceEmojiShortcodes, useEmojiShortcodeNames } from '../../utils/emojiShortcodes';
import { computeFloatingPosition, type AnchorRect, type Placement } from '../../hooks/useFloatingPosition';
import { useProfileMemberRoles, useProfileOwnedSpace } from '../../hooks/useProfileMember';
import { useShownStatus } from '../../hooks/useShownStatus';
import { viewerCanEditMemberRoles } from '../../utils/roleHierarchy';
import { ProfileRoles } from './ProfileRoles';
import { ProfileSpaceNickname } from './ProfileSpaceNickname';
import { useActivityStore, activitiesFor } from '../../stores/activityStore';
import { ProfileActivities } from './ProfileActivities';
import { ProfileVoiceGame } from './ProfileVoiceGame';
import { ProfileStatusPicker } from './ProfileStatusPicker';
import { useBackLayer } from '../../hooks/useBackLayer';

/** Gap between the card and the element it was opened from. */
const ANCHOR_OFFSET = 8;

/** Fallback when the space store is stubbed (tests): no locked channel. */
const EMPTY_CHANNEL_PERMS: ReadonlyMap<string, string> = new Map();

interface UserProfilePopoutProps {
  user: User;
  onClose: () => void;
  /** Rect of the element the card was opened from. */
  anchor: AnchorRect;
  placement?: Placement;
  /** The space member the card was opened for; shows their roles in that space. */
  member?: ProfileMemberContext | null;
  /** Offer the status picker when the card depicts the signed-in user (`ProfileCardOptions`). */
  statusPicker?: boolean;
}

export function UserProfilePopout({ user: propUser, onClose, anchor, placement = 'right', member = null, statusPicker = false }: UserProfilePopoutProps) {
  useEmojiShortcodeNames();
  const { t } = useTranslation(['social', 'common', 'voice']);
  const navigate = useNavigate();
  const f = useFormatters();
  const openModal = useUIStore((s) => s.openModal);
  const addToast = useUIStore((s) => s.addToast);
  const user = useCanonicalUserView(propUser);
  const displayName = userDisplayName(user);
  const shownStatus = useShownStatus(user, user.status);
  const selfId = useAuthStore(s => s.user?.id);
  const revision = useAuthStore(s => s.sessionRevision);
  const isYou = user.id === selfId;
  const activities = useActivityStore((s) =>
    isYou && s.myActivities ? s.myActivities : activitiesFor(s.userActivities, user.id),
  );
  const roles = useProfileMemberRoles(member);
  const ownedSpace = useProfileOwnedSpace(member);
  const isMobile = useUIStore((s) => s.isMobile);
  useBackLayer(true, onClose);
  // Edit Roles opens the member role editor, which is desktop-only. It is
  // offered by the rule the editor gates with (permissions.md, "Role
  // hierarchy"), read from the loaded space the card was opened in.
  const canEditRoles = useSpaceStore((s) => {
    if (!member || s.currentSpaceId !== member.spaceId) return false;
    const space = s.spaces.find((sp) => sp.id === member.spaceId);
    const target = s.members.find((m) => m.userId === member.userId);
    if (!space || !target) return false;
    return viewerCanEditMemberRoles(space, s.members, s.roles, s.spacePermissions.get(space.id), target);
  }) && !isMobile;

  const [mutualCounts, setMutualCounts] = useState<{ friends: number; spaces: number } | null>(null);

  // Native account IDs identify the sharer. LiveKit is authoritative in our
  // connected room; visible WS presence decides elsewhere.
  const voiceUsers = useVoiceStore((s) => s.voiceUsers);
  const screenParticipants = useVoiceStore((s) => s.participants);
  const currentVoiceChannelId = useVoiceStore((s) => s.currentVoiceChannelId);
  const voiceUserStates = useVoiceStore((s) => s.voiceUserStates);
  const watchingStreams = useVoiceStore((s) => s.watchingStreams);
  const watchingChannels = useVoiceStore((s) => s.watchingChannels);
  const channelPermissions = useSpaceStore((s) => s.channelPermissions) ?? EMPTY_CHANNEL_PERMS;
  const screenShareChannelId = useMemo(() => {
    if (!member || member.userId !== user.id || isYou) return null;
    // An inconsistent snapshot with several seats must not select a room.
    if ([...voiceUsers.values()].filter(ids => ids.includes(member.userId)).length !== 1) return null;
    for (const [cid, ids] of voiceUsers) {
      if (!ids.includes(member.userId)) continue;
      // Participants are this room's only: WS presence decides elsewhere.
      const live = cid === currentVoiceChannelId
        ? screenParticipants.find((p) => p.userId === member.userId)
        : undefined;
      const sharing = live
        ? live.isScreenSharing
        : (voiceUserStates.get(member.userId)?.isScreenSharing ?? false);
      if (sharing) return cid;
    }
    return null;
  }, [member, user.id, isYou, voiceUsers, screenParticipants, currentVoiceChannelId, voiceUserStates]);
  const isWatchingShare = screenShareChannelId !== null && !!member
    && watchingStreams.has(member.userId)
    && watchingChannels.get(member.userId) === screenShareChannelId;  const canWatchChannel = screenShareChannelId !== null
    && hasPermissionBit(channelPermissions.get(screenShareChannelId), PermissionBits.CONNECT);

  useEffect(() => {
    let alive = true;
    setMutualCounts(null);
    void api.users.getMutuals(user.id)
      .then((data) => { if (alive && revision === useAuthStore.getState().sessionRevision) setMutualCounts({ friends: data.mutualFriends.length, spaces: data.mutualSpaces.length }); })
      .catch(() => {});
    return () => { alive = false; };
  }, [user.id, revision]);

  // Placed off the card's *measured* size rather than a guessed height: the card
  // grows with the bio, the custom status and the mutuals row, so any constant
  // here would cut tall cards off at the bottom of the viewport.
  const cardRef = useRef<HTMLDivElement>(null);
  const [placed, setPlaced] = useState<{ top: number; left: number } | null>(null);

  useLayoutEffect(() => {
    const card = cardRef.current;
    if (!card) return;

    const place = () => {
      const { width, height } = card.getBoundingClientRect();
      // 'start': the card's top edge lines up with the row it came from, the
      // way it always has — centring a tall card on a 32px avatar would drag it
      // up over unrelated content.
      const next = computeFloatingPosition(anchor, width, height, placement, ANCHOR_OFFSET, 'start');
      setPlaced((prev) =>
        prev && prev.top === next.top && prev.left === next.left
          ? prev
          : { top: next.top, left: next.left },
      );
    };

    place();
    const observer = new ResizeObserver(place);
    observer.observe(card);
    window.addEventListener('resize', place);
    return () => {
      observer.disconnect();
      window.removeEventListener('resize', place);
    };
  }, [anchor, placement]);

  const handleSendMessage = async () => {
    try {
      const rowId = await openDirectMessage(user.id);
      if (revision !== useAuthStore.getState().sessionRevision) return;
      useUIStore.getState().setShowDms(true);
      onClose();
      navigate(`/channels/@me/${rowId}`);
    } catch (err) {
      if (revision === useAuthStore.getState().sessionRevision) addToast(t('social:sendMessage.failed', { reason: describeError(err) }), 'warning');
    }
  };

  const handleViewFullProfile = () => {
    onClose();
    openModal('userProfile', { userId: user.id, user, member });
  };

  const handleEditRoles = () => {
    if (!member) return;
    onClose();
    openModal('memberRoles', { spaceId: member.spaceId, userId: member.userId });
  };

  const handleWatchStream = () => {
    if (!member || !screenShareChannelId) return;
    onClose();
    watchUserScreen(screenShareChannelId, member.userId, navigate);
  };

  const handleStopWatchingStream = () => {
    if (!member || !screenShareChannelId) return;
    stopWatchingUserScreen(member.userId, screenShareChannelId);
  };

  const handleAvatarClick = (event: React.MouseEvent) => {
    event.stopPropagation();
    handleViewFullProfile();
  };

  const bannerSrc = uploadUrl(user.banner);
  const bannerFallback = user.accentColor
    ? mutedGradient(user.accentColor, adjustColor(user.accentColor, -40))
    : (() => {
        const g = getAvatarGradient(user.id, displayName, user.avatarColor);
        return mutedGradient(g.from, g.to);
      })();

  // Parked off-screen for the one layout pass before the card knows how tall it
  // is; `useLayoutEffect` places it before the browser paints, so it never
  // renders visibly in the wrong spot.
  const cardStyle = placed ?? { top: -9999, left: -9999 };

  return (
    <div
      ref={cardRef}
      data-user-profile-popout
      className="fixed z-[200] w-[340px] max-h-[calc(calc(100*var(--app-vh))-32px)] overflow-y-auto scrollbar-thin rounded-[12px] animate-fade-in select-none glass-modal"
      style={cardStyle}
    >
      {/* Banner */}
      <div
        className="h-[80px] rounded-t-[12px]"
        style={bannerSrc
          ? { backgroundImage: `url(${bannerSrc})`, backgroundSize: 'cover', backgroundPosition: 'center' }
          : { background: bannerFallback }
        }
      />

      {/* Body */}
      <div className="px-4 pb-4 relative">
        {/* Avatar */}
        {/* The picture escalates to the full profile — the card is a preview, and
            clicking the face is the obvious way to ask for the whole thing. It
            deliberately does NOT reopen the card (see issue #37). */}
        <Avatar
          src={user.avatar}
          name={displayName}
          size={80}
          status={shownStatus}
          userId={user.id}
          user={user}
          onClick={handleAvatarClick}
          ring={{ width: 4, color: 'var(--glass-ring)' }}
          className="mt-[-44px] mb-3"
        />

        {/* Name & info */}
        <div>
          <ProfileSpaceNickname member={member} />
          <div className="flex items-center gap-2">
            <span className="text-[16px] font-semibold leading-tight">{displayName}</span>
            {user.isBot && <BotBadge />}
          </div>
          <div className="text-[13px] text-txt-tertiary">
            <Username username={user.username} showAt className="text-[13px] text-txt-tertiary" />
          </div>
          {user.customStatus && (
            <div className="text-[13px] text-txt-secondary italic mt-1">
              {replaceEmojiShortcodes(user.customStatus)}
            </div>
          )}
          {/* Screen share controls: a member publishing a screen gets Watch
              here (below the @name, above the sections below); while the
              viewer is watching it reads Stop watching instead. */}
          {screenShareChannelId && member && !isYou && (
            isWatchingShare ? (
              <button
                onClick={handleStopWatchingStream}
                aria-label={t('voice:stream.stopWatching')}
                className="w-full mt-3 py-2 touch:min-h-10 rounded-lg text-[13px] font-medium text-txt-secondary hover:text-txt-primary bg-transparent hover:bg-tint/[0.04] transition-colors"
              >
                {t('voice:stream.stopWatching')}
              </button>
            ) : (
              <button
                onClick={handleWatchStream}
                disabled={!canWatchChannel}
                aria-label={t('voice:stream.watch')}
                title={t('voice:stream.watch')}
                className="w-full mt-3 py-2 touch:min-h-10 rounded-lg text-[13px] font-semibold text-white bg-accent-primary hover:bg-accent-primary/80 disabled:cursor-not-allowed disabled:opacity-50 transition-colors"
              >
                {t('voice:stream.watchShort')}
              </button>
            )
          )}
          <ProfileVoiceGame userId={user.id} onAction={onClose} />
        </div>

        {statusPicker && isYou && (
          <>
            <div className="border-t border-tint/[0.06] my-3" />
            <ProfileStatusPicker />
          </>
        )}

        {/* Dynamic Activities (Gaming, Music with progress, Streaming, etc.) */}
        <ProfileActivities activities={activities} skipCustom={!!user.customStatus} />

        {/* Bio */}
        {user.bio && (
          <>
            <div className="border-t border-tint/[0.06] my-3" />
            <div>
              <span className="text-[11px] uppercase tracking-wide font-semibold text-txt-tertiary">
                {t('social:profile.aboutMe')}
              </span>
              <ProfileBio bio={user.bio} />
            </div>
          </>
        )}

        {(roles.length > 0 || ownedSpace) && (
          <>
            <div className="border-t border-tint/[0.06] my-3" />
            <ProfileRoles roles={roles} ownerSpace={ownedSpace} />
          </>
        )}

        <div className="border-t border-tint/[0.06] my-3" />

        {/* Member since + Mutuals */}
        <div className="space-y-1.5">
          <div>
            <span className="text-[11px] uppercase tracking-wide font-semibold text-txt-tertiary">
              {t('social:profile.memberSince')}
            </span>
            <span className="text-[12px] text-txt-secondary ml-2">
              {f.formatMediumDate(user.createdAt)}
            </span>
          </div>
          {mutualCounts && (mutualCounts.friends > 0 || mutualCounts.spaces > 0) && (
            <div className="text-[12px] text-txt-tertiary">
              {mutualCounts.friends > 0 && (
                <span>{t('social:mutuals.friends', { count: mutualCounts.friends })}</span>
              )}
              {mutualCounts.friends > 0 && mutualCounts.spaces > 0 && (
                <span className="mx-1">&middot;</span>
              )}
              {mutualCounts.spaces > 0 && (
                <span>{t('social:mutuals.spaces', { count: mutualCounts.spaces })}</span>
              )}
            </div>
          )}
        </div>

        {/* Actions. Nobody sends themselves a message. */}
        {!isYou && (
          <button
            onClick={handleSendMessage}
            className="w-full mt-3 py-2 touch:min-h-10 rounded-lg text-[13px] font-medium text-txt-primary bg-tint/[0.06] hover:bg-tint/[0.10] border border-tint/[0.08] transition-colors"
          >
            {t('social:profile.sendMessage')}
          </button>
        )}
        {canEditRoles && (
          <button
            onClick={handleEditRoles}
            className="w-full mt-1.5 py-2 touch:min-h-10 rounded-lg text-[13px] font-medium text-txt-secondary hover:text-txt-primary bg-transparent hover:bg-tint/[0.04] transition-colors"
          >
            {t('social:profile.editRoles')}
          </button>
        )}
        <button
          onClick={handleViewFullProfile}
          className="w-full mt-1.5 py-2 touch:min-h-10 rounded-lg text-[13px] font-medium text-txt-tertiary hover:text-txt-secondary bg-transparent hover:bg-tint/[0.04] transition-colors"
        >
          {t('social:profile.viewFull')}
        </button>
      </div>
    </div>
  );
}
