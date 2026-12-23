import { Trans, useTranslation } from 'react-i18next';
import { useMessageJump } from './messageJumpContext';
import { PinIcon } from './PinIcon';

/**
 * The timeline row of a pin, in a space channel or a DM: "<actor> pinned a
 * message". The link jumps to the pinned message; it may since have been
 * unpinned, or deleted, and the jump then says it is unavailable.
 */
export function PinnedSystemRow({ messageId, actorName }: { messageId: string; actorName: string }) {
  const { t } = useTranslation(['chat']);
  const jumpToMessage = useMessageJump();
  return (
    <div className="flex items-center justify-center gap-1.5 py-1 px-4 select-none">
      <PinIcon size={14} className="text-txt-tertiary flex-shrink-0" />
      <span className="text-xs text-txt-tertiary min-w-0 break-words">
        <Trans
          t={t}
          i18nKey="chat:pins.system"
          values={{ actor: actorName }}
          components={{
            message: jumpToMessage
              ? <button type="button" className="text-txt-secondary font-medium hover:underline hover:text-txt-primary" onClick={() => jumpToMessage(messageId)} />
              : <span />,
          }}
        />
      </span>
    </div>
  );
}
