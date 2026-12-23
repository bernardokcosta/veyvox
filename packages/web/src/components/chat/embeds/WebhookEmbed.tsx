import type { Embed } from '@veyvox/shared';
import { MarkdownRenderer } from '../MarkdownRenderer';
import { useOpenImagePreview } from '../messageImagePreview';

interface WebhookEmbedProps {
  embed: Embed;
  channelId: string | null;
}

/** A card an incoming webhook supplied. Its text is markdown, as the message's own is. */
export function WebhookEmbed({ embed, channelId }: WebhookEmbedProps) {
  const openImagePreview = useOpenImagePreview();
  const { author, title, url, description, fields, footer, image, thumbnail } = embed;

  return (
    <div
      className="mt-2 flow-root max-w-[520px] rounded-[4px] bg-surface-channel border-l-4 border-border-hard p-3 space-y-2 text-[14px] leading-[1.35] text-txt-message break-words whitespace-pre-wrap"
      style={{ borderLeftColor: embed.color ?? undefined }}
      dir="auto"
    >
      {thumbnail && (
        <div data-embed-thumbnail className="float-right ml-3 w-16 h-16">
          <img
            src={thumbnail}
            alt=""
            loading="lazy"
            referrerPolicy="no-referrer"
            className="w-full h-full object-cover rounded-[4px] cursor-pointer hover:opacity-90 transition-opacity"
            onClick={(e) => openImagePreview(thumbnail, e.currentTarget)}
          />
        </div>
      )}
      {author && <div className="text-[12px] font-medium text-txt-tertiary">{author}</div>}
      {title && (url ? (
        <a href={url} target="_blank" rel="noopener noreferrer" className="block text-[16px] font-semibold text-txt-link hover:underline">
          {title}
        </a>
      ) : (
        <div className="text-[16px] font-semibold text-txt-primary">{title}</div>
      ))}
      {description && <div><MarkdownRenderer content={description} channelId={channelId} /></div>}
      {fields && (
        <dl className="grid grid-cols-1 desktop:grid-cols-3 gap-2">
          {fields.map((field, i) => (
            <div key={i} className={field.inline ? 'min-w-0' : 'min-w-0 col-span-full'}>
              <dt className="font-semibold text-txt-primary">{field.name}</dt>
              <dd><MarkdownRenderer content={field.value} channelId={channelId} /></dd>
            </div>
          ))}
        </dl>
      )}
      {image && (
        <img
          src={image}
          alt=""
          loading="lazy"
          referrerPolicy="no-referrer"
          className="max-w-full max-h-[300px] rounded-[4px] cursor-pointer hover:opacity-90 transition-opacity"
          onClick={(e) => openImagePreview(image, e.currentTarget)}
        />
      )}
      {footer && <div className="text-[12px] text-txt-tertiary">{footer}</div>}
    </div>
  );
}
