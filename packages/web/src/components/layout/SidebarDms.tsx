import { useMemo, useState, type ReactNode } from 'react';
import { useTranslation } from 'react-i18next';
import { useNavigate } from 'react-router-dom';
import type { DmChannel, User, UserStatus } from '@veyvox/shared';
import { useAuthStore } from '../../stores/authStore';
import { useChatStore } from '../../stores/chatStore';
import { useContextMenuStore } from '../../stores/contextMenuStore';
import { useSidebarDmStore } from '../../stores/sidebarDmStore';
import { useSpaceStore } from '../../stores/spaceStore';
import { useUIStore } from '../../stores/uiStore';
import { useUnreadCountStore } from '../../stores/unreadCountStore';
import { formatDmHeaderName } from '../../utils/dmFormatters';
import { userDisplayName } from '../../utils/identity';
import { sidebarDmList } from '../../utils/sidebarDms';
import { useCanonicalUserView } from '../../utils/userViewLookup';
import { Avatar } from '../ui/Avatar';
import { AvatarStack } from '../ui/AvatarStack';
import { Tooltip } from '../ui/Tooltip';
import { sidebarDmMenuItem } from './sidebarDmMenuItem';
import { UnreadCountBadge } from './UnreadCountBadge';

/** The direct conversations between the home button and the spaces (`sidebarDmList`). */
export function SidebarDms() {
  const dmChannels = useSpaceStore((s) => s.dmChannels);
  const kept = useSidebarDmStore((s) => s.kept);
  const unread = useChatStore((s) => s.unreadChannels);
  const list = useMemo(() => sidebarDmList(dmChannels, kept, unread), [dmChannels, kept, unread]);
  if (list.length === 0) return null;
  return (
    <>
      <div className="w-8 h-[2px] bg-tint/[0.06] rounded-full mb-1.5 shrink-0" />
      {list.map(({ dm }) => <SidebarDm key={dm.id} dm={dm} />)}
    </>
  );
}

function SidebarDm({ dm }: { dm: DmChannel }) {
  const selfId = useAuthStore((s) => s.user?.id ?? null);
  const others = dm.members.filter((member) => member.id !== selfId);
  if (dm.ownerId) {
    return (
      <SidebarDmButton dm={dm} name={formatDmHeaderName(dm, selfId)} avatar={<AvatarStack members={others} size={40} border="channel" iconUrl={dm.icon} />} />
    );
  }
  return others[0] ? <OneOnOne dm={dm} partner={others[0]} /> : null;
}

function OneOnOne({ dm, partner }: { dm: DmChannel; partner: User }) {
  const view = useCanonicalUserView(partner);
  const name = userDisplayName(view);
  return <SidebarDmButton dm={dm} name={name} status={view.status} avatar={<Avatar src={view.avatar} name={name} size={40} userId={view.id} user={view} />} />;
}

const STATUS_CLASS: Record<UserStatus, string> = {
  online: 'bg-status-online',
  idle: 'bg-status-idle',
  dnd: 'bg-status-dnd',
  offline: 'bg-status-offline',
};

const STATUS_LABEL = {
  online: 'common:states.online',
  idle: 'common:states.idle',
  dnd: 'common:states.doNotDisturb',
  offline: 'common:states.offline',
} as const satisfies Record<UserStatus, string>;

function SidebarDmButton({ dm, name, avatar, status }: { dm: DmChannel; name: string; avatar: ReactNode; status?: UserStatus }) {
  const { t } = useTranslation(['spaces', 'common']);
  const navigate = useNavigate();
  const [hovered, setHovered] = useState(false);
  const showDms = useUIStore((s) => s.showDms);
  const active = useChatStore((s) => s.currentChannelId === dm.id) && showDms;
  const isUnread = useChatStore((s) => s.unreadChannels.has(dm.id));
  const count = useUnreadCountStore((s) => s.counts[dm.id] ?? 0);
  const openContextMenu = useContextMenuStore((s) => s.open);

  const open = () => {
    useUIStore.getState().setShowDms(true);
    useSpaceStore.getState().setCurrentSpace(null);
    useChatStore.getState().setCurrentChannel(dm.id);
    navigate(`/channels/@me/${encodeURIComponent(dm.id)}`);
  };

  return (
    <div
      className="relative flex items-center mb-1.5 w-full justify-center"
      onMouseEnter={() => setHovered(true)}
      onMouseLeave={() => setHovered(false)}
      onContextMenu={(e) => {
        e.preventDefault();
        openContextMenu({ x: e.clientX, y: e.clientY }, [sidebarDmMenuItem(dm.id)]);
      }}
    >
      <div className="absolute left-0 w-1 h-10 flex items-center">
        <div className={`bg-txt-primary rounded-r-full transition-all duration-200 origin-left w-1 ${active ? 'h-8' : hovered ? 'h-4' : isUnread ? 'h-2' : 'h-2 scale-0'}`} />
      </div>
      <Tooltip content={name} position="right" delay={300}>
        <div className="relative">
          <button
            type="button"
            onClick={open}
            aria-label={name}
            aria-current={active ? 'page' : undefined}
            className={`w-10 h-10 flex items-center justify-center overflow-hidden [transition:border-radius_0.2s] ${active ? 'rounded-[13px]' : 'rounded-[20px] hover:rounded-[13px]'}`}
          >
            {avatar}
          </button>
          {/* Beside the button, whose rounded clip would cut it. */}
          {status && (
            <span className="absolute -bottom-0.5 -right-0.5 w-[14px] h-[14px] rounded-full bg-surface-base flex items-center justify-center pointer-events-none">
              <span className={`w-2 h-2 rounded-full ${STATUS_CLASS[status]}`} />
              <span className="sr-only">{t(STATUS_LABEL[status])}</span>
            </span>
          )}
          {isUnread && count > 0 && (
            <UnreadCountBadge
              count={count}
              label={count > 99 ? t('spaces:sidebar.dmUnreadMessagesOver99') : t('spaces:sidebar.dmUnreadMessages', { count })}
            />
          )}
        </div>
      </Tooltip>
    </div>
  );
}
