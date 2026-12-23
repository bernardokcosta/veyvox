import { useTranslation } from 'react-i18next';

interface WebhookBadgeProps {
  /** The webhook's own name, told on hover when the message was sent under another one. */
  sentBy?: string;
  className?: string;
}

/** The `BotBadge` of a message that no account wrote. */
export function WebhookBadge({ sentBy, className = '' }: WebhookBadgeProps) {
  const { t } = useTranslation('chat');

  return (
    <span
      title={sentBy}
      className={`inline-flex items-center px-1.5 py-0.5 rounded-full text-[10px] font-semibold border-2 border-purple-500 text-purple-500 leading-none ${className}`}
    >
      {t('message.webhook')}
    </span>
  );
}
