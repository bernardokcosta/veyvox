import type { Embed } from './types.js';

/**
 * What a preview shows for a message without text: the title and description of
 * the first webhook card that has either, else its author or first field. Empty
 * when no card has text. Link previews never count, since the message that has
 * one also has the link.
 */
export function webhookCardText(embeds: readonly Embed[] | undefined): string {
  for (const embed of embeds ?? []) {
    if (embed.embedType !== 'webhook') continue;
    const field = embed.fields?.[0];
    const text = [embed.title, embed.description].filter(Boolean).join(' \u2013 ')
      || embed.author || (field && `${field.name}: ${field.value}`) || embed.footer;
    if (text) return text;
  }
  return '';
}
