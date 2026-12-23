import React from 'react';
import type { Embed } from '@veyvox/shared';
import { GenericEmbed } from './embeds/GenericEmbed';
import { VideoEmbed } from './embeds/VideoEmbed';
import { ImageEmbed } from './embeds/ImageEmbed';
import { RichEmbed } from './embeds/RichEmbed';
import { WebhookEmbed } from './embeds/WebhookEmbed';

interface EmbedRendererProps {
  embed: Embed;
  /** The channel of the message, which the mentions in a webhook's card resolve against. */
  channelId: string | null;
}

export function EmbedRenderer({ embed, channelId }: EmbedRendererProps) {
  switch (embed.embedType) {
    case 'video':
      // i18n-check: allow-literal (switch/case punctuation between JSX returns, not text)
      return <VideoEmbed embed={embed} />;

    case 'image':
      // i18n-check: allow-literal (switch/case punctuation between JSX returns, not text)
      return <ImageEmbed embed={embed} />;

    case 'audio':
      return (
        <div className="mt-2 max-w-[400px] bg-surface-channel rounded-[4px] border-l-4 border-border-hard p-3">
          {embed.title && (
            <a
              href={embed.url}
              target="_blank"
              rel="noopener noreferrer"
              className="text-[14px] text-txt-link font-semibold hover:underline block mb-2 truncate"
            >
              {embed.title}
            </a>
          )}
          <audio
            src={embed.url}
            controls
            preload="metadata"
            className="w-full"
          />
        </div>
      );

    case 'rich':
      // i18n-check: allow-literal (switch/case punctuation between JSX returns, not text)
      return <RichEmbed embed={embed} />;

    case 'webhook':
      // i18n-check: allow-literal (switch/case punctuation between JSX returns, not text)
      return <WebhookEmbed embed={embed} channelId={channelId} />;

    case 'generic':
    default:
      return <GenericEmbed embed={embed} />;
  }
}
