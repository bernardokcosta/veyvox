import React, { useEffect, useRef } from 'react';
import { useTranslation } from 'react-i18next';
import { createPortal } from 'react-dom';
import { useFloatingPosition } from '../../hooks/useFloatingPosition';
import { hasUnseenPins, useChatStore } from '../../stores/chatStore';
import { useAuthStore } from '../../stores/authStore';
import { Avatar } from '../ui/Avatar';
import { formatters } from '../../i18n/formatters';
import type { PinWithMessage } from '@veyvox/shared';
import { webhookCardText } from '@veyvox/shared/src/webhookCards';
import { useBackLayer } from '../../hooks/useBackLayer';

/** Shared empty board: a `?? []` inside the selector below returns a new array
 * on every store change and re-renders (then loops) forever. */
const EMPTY_PINS: PinWithMessage[] = [];

interface PinnedMessagesPopoverProps {
  open: boolean;
  onClose: () => void;
  anchorRef: React.RefObject<HTMLElement | null>;
  channelId: string;
  /** May unpin any pin, not only their own: MANAGE_MESSAGES in a channel, anyone in a DM. */
  canManageMessages: boolean;
  /** Nobody may unpin: a 1-on-1 whose partner was deleted. */
  readOnly?: boolean;
  onJumpToMessage: (messageId: string) => void;
}

function PinRow({ pin, canUnpin, onJump, onUnpin }: {
  pin: PinWithMessage;
  canUnpin: boolean;
  onJump: (messageId: string) => void;
  onUnpin: (messageId: string) => void;
}) {
  const { t } = useTranslation(['chat']);
  const msg = pin.message;
  return (
    <div className="w-full px-3 py-2.5 hover:bg-interactive-hover transition-colors flex items-start gap-2.5 group/pin">
      <button
        onClick={() => onJump(pin.messageId)}
        className="flex-1 min-w-0 text-left flex items-start gap-2.5"
        title={t('chat:pins.jump')}
      >
        <div className="flex-shrink-0 mt-0.5">
          <Avatar src={null} name={msg?.user.username ?? '?'} size={28} user={msg?.user} />
        </div>
        <div className="flex-1 min-w-0">
          <div className="flex items-baseline gap-1.5">
            <span className="text-[13px] font-semibold text-txt-primary truncate">
              {msg?.user.displayName ?? msg?.user.username ?? t('chat:pins.deletedMessage')}
            </span>
            {msg && (
              <span className="text-[10px] text-txt-tertiary flex-shrink-0">
                {formatters.formatDateTime(msg.createdAt)}
              </span>
            )}
          </div>
          <div className="text-[13px] text-txt-secondary leading-[1.4] line-clamp-2 mt-0.5">
            {msg?.content || webhookCardText(msg?.embeds) || (msg?.attachments.length || msg?.embeds.length ? t('chat:pins.attachmentOnly') : t('chat:pins.deletedMessage'))}
          </div>
        </div>
      </button>
      {canUnpin && (
        <button
          onClick={() => onUnpin(pin.messageId)}
          className="flex-shrink-0 mt-1 px-2 h-7 touch:h-10 text-[12px] text-txt-tertiary hover:text-txt-danger hover:bg-interactive-hover rounded transition-colors desktop:opacity-0 touch:opacity-100 desktop:group-hover/pin:opacity-100 desktop:focus-visible:opacity-100"
          title={t('chat:menu.unpinMessage')}
        >
          {t('chat:pins.unpin')}
        </button>
      )}
    </div>
  );
}

export function PinnedMessagesPopover({ open, onClose, anchorRef, channelId, canManageMessages, readOnly = false, onJumpToMessage }: PinnedMessagesPopoverProps) {
  const { t } = useTranslation(['chat']);
  const floatingRef = useRef<HTMLDivElement>(null);
  const pins = useChatStore((s) => s.pinnedByChannel.get(channelId)) ?? EMPTY_PINS;
  const loadPins = useChatStore((s) => s.loadPins);
  const unpinMessage = useChatStore((s) => s.unpinMessage);
  const myId = useAuthStore(s => s.user?.id);
  const revision = useAuthStore(s => s.sessionRevision);

  const { style } = useFloatingPosition(anchorRef, floatingRef, { placement: 'bottom', offset: 8, enabled: open });

  useBackLayer(open, onClose);

  useEffect(() => {
    if (open) void loadPins(channelId);
  }, [open, channelId, loadPins, revision]);

  // Shown is seen, also for a pin that arrives while the panel is open.
  const unseen = useChatStore((s) => hasUnseenPins(s, channelId, myId));
  const ackPins = useChatStore((s) => s.ackPins);
  useEffect(() => {
    if (open && unseen) ackPins(channelId);
  }, [open, unseen, channelId, ackPins]);

  useEffect(() => {
    if (!open) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape') onClose();
    };
    const onPointer = (e: PointerEvent) => {
      if (floatingRef.current && !floatingRef.current.contains(e.target as Node) && !(anchorRef.current?.contains(e.target as Node))) {
        onClose();
      }
    };
    window.addEventListener('keydown', onKey);
    window.addEventListener('pointerdown', onPointer);
    return () => {
      window.removeEventListener('keydown', onKey);
      window.removeEventListener('pointerdown', onPointer);
    };
  }, [open, onClose, anchorRef]);

  if (!open) return null;
  return createPortal(
    <div ref={floatingRef} style={style} role="dialog" aria-label={t('chat:pins.title')} className="glass z-50 w-[380px] max-w-[calc(calc(100*var(--app-vw))-16px)] max-h-[min(500px,calc(70*var(--app-vh)))] overflow-y-auto rounded-xl py-1.5">
      <div className="px-3 py-2 text-[11px] font-semibold uppercase tracking-wider text-txt-tertiary">
        {t('chat:pins.title')} · {pins.length}
      </div>
      {pins.length === 0 && (
        <div className="px-3 py-6 text-sm text-txt-tertiary text-center">{t('chat:pins.empty')}</div>
      )}
      {pins.map((pin) => (
        <PinRow
          key={pin.messageId}
          pin={pin}
          canUnpin={!readOnly && (canManageMessages || (pin.pinnedById !== null && pin.pinnedById === myId))}
          onJump={(id) => { onJumpToMessage(id); onClose(); }}
          onUnpin={(id) => void unpinMessage(id, channelId)}
        />
      ))}
    </div>,
    document.body,
  );
}
