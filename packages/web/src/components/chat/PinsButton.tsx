import { useEffect, useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { hasPermissionBit, PermissionBits } from '../../utils/permissions';
import { useAuthStore } from '../../stores/authStore';
import { hasUnseenPins, useChatStore } from '../../stores/chatStore';
import { useIsDmChannel, useSpaceStore } from '../../stores/spaceStore';
import { PinnedMessagesPopover } from './PinnedMessagesPopover';
import { PinIcon } from './PinIcon';

/**
 * Loads the pins of the open conversation, so the button's count and the
 * messages' Unpin are right without opening the panel. A restored URL can
 * precede ready's metadata: nothing is asked before the conversation is known
 * as a text channel or a DM.
 */
export function usePinsPreload(channelId: string | null | undefined): void {
  const loadPins = useChatStore((s) => s.loadPins);
  const channel = useSpaceStore((s) => s.spaceChannelIndex.get(channelId ?? ''));
  const isDm = useIsDmChannel(channelId ?? '') === true;
  useEffect(() => {
    if (channelId && (isDm || channel?.type === 'text')) void loadPins(channelId);
  }, [channelId, channel, isDm, loadPins]);
}

interface PinsButtonProps {
  channelId: string;
  /** A 1-on-1 whose partner was deleted: its pins can be read, not changed. */
  readOnlyDm?: boolean;
  onJumpToMessage: (messageId: string) => void;
}

/**
 * The header button of a text channel or DM, on both layouts, that opens its
 * pinned messages. It shows how many there are, and a dot while somebody
 * else's pin has not been seen. Mount it with the channel id as `key`, so the
 * panel closes when the conversation changes.
 */
export function PinsButton({ channelId, readOnlyDm = false, onJumpToMessage }: PinsButtonProps) {
  const { t } = useTranslation(['chat']);
  const buttonRef = useRef<HTMLButtonElement>(null);
  const [open, setOpen] = useState(false);
  const count = useChatStore((s) => s.pinnedByChannel.get(channelId)?.length ?? 0);
  const myId = useAuthStore((s) => s.user?.id);
  const unseen = useChatStore((s) => hasUnseenPins(s, channelId, myId));
  const isDm = useIsDmChannel(channelId) === true;
  const canManageMessages = useSpaceStore((s) => hasPermissionBit(s.channelPermissions.get(channelId), PermissionBits.MANAGE_MESSAGES));
  const label = unseen ? t('chat:pins.titleUnseen') : t('chat:pins.title');
  return (
    <>
      <button
        ref={buttonRef}
        type="button"
        onClick={() => setOpen(!open)}
        className={`relative w-8 h-8 touch:w-10 touch:h-10 flex-shrink-0 flex items-center justify-center transition-colors rounded-[6px] ${open ? 'text-txt-primary bg-interactive-active' : 'text-txt-secondary desktop:text-txt-tertiary hover:text-txt-primary hover:bg-interactive-hover'}`}
        title={label}
        aria-label={label}
        aria-haspopup="dialog"
        aria-expanded={open}
      >
        <PinIcon size={20} />
        {count > 0 && (
          <span className="absolute -top-0.5 -right-0.5 min-w-[16px] h-4 px-0.5 rounded-full bg-accent-primary text-white text-[10px] font-semibold flex items-center justify-center">
            {count > 99 ? '99+' : count}
          </span>
        )}
        {unseen && <span data-testid="pins-unseen" className="absolute bottom-0.5 right-0.5 w-2.5 h-2.5 rounded-full bg-accent-rose border-2 border-surface-chat" />}
      </button>
      <PinnedMessagesPopover
        open={open}
        onClose={() => setOpen(false)}
        anchorRef={buttonRef}
        channelId={channelId}
        canManageMessages={isDm || canManageMessages}
        readOnly={readOnlyDm}
        onJumpToMessage={onJumpToMessage}
      />
    </>
  );
}
