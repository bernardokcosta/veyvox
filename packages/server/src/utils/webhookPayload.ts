import { MAX_MESSAGE_LENGTH, type Embed, type EmbedField } from '@veyvox/shared';
import { isVisibleSingleLine, WEBHOOK_NAME_MAX_LENGTH } from '@veyvox/shared/src/constants.js';
import { splitMentions } from '@veyvox/shared/src/mentions.js';
import type { ErrorCode } from '@veyvox/shared/src/errors.js';

/**
 * Turns what an integration posts into a message: the Discord webhook body, or
 * the Slack one normalized into it. Pure: nothing here reads the database or
 * the network. Every value comes from someone who only holds a URL, so fields
 * are copied one by one and anything unknown is dropped
 * (docs/systems/webhooks.md, "Payloads").
 */

const EMBED_LIMITS = {
  count: 10, title: 256, description: 4096, author: 256, footer: 2048,
  fields: 25, fieldName: 256, fieldValue: 1024, totalText: 6000,
} as const;
const URL_MAX_LENGTH = 2048;
const ALLOWED_MENTION_IDS_MAX = 100;
const ALLOWED_MENTION_KINDS: readonly unknown[] = ['users', 'roles', 'everyone'];

type JsonRecord = Record<string, unknown>;

export interface WebhookIdentity {
  name: string;
  avatar: string | null;
}

/** A card before it is tied to a message. */
export type WebhookCard = Omit<Embed, 'id' | 'messageId' | 'dmMessageId' | 'createdAt'>;

export interface WebhookPost extends WebhookIdentity {
  content: string | null;
  /** The role tokens the sender lets alert. The space's own settings still decide. */
  mentionRoleIds: string[];
  cards: WebhookCard[];
}

export type WebhookPayloadResult =
  | { ok: true; post: WebhookPost }
  | { ok: false; code: Extract<ErrorCode, 'invalid_body' | 'content_too_long' | 'message_empty'> };

/** A field that is there but not usable. Absent and blank fields are null: integrations send both. */
class InvalidPayload extends Error {}

function isRecord(value: unknown): value is JsonRecord {
  return typeof value === 'object' && value !== null && !Array.isArray(value);
}

function optionalText(value: unknown, max: number): string | null {
  if (value === undefined || value === null) return null;
  if (typeof value !== 'string' || value.length > max) throw new InvalidPayload();
  return value.trim() ? value : null;
}

function requiredText(value: unknown, max: number): string {
  const text = optionalText(value, max);
  if (text === null) throw new InvalidPayload();
  return text;
}

function optionalRecord(value: unknown): JsonRecord {
  if (value === undefined || value === null) return {};
  if (!isRecord(value)) throw new InvalidPayload();
  return value;
}

function optionalList(value: unknown, max: number): unknown[] {
  if (value === undefined || value === null) return [];
  if (!Array.isArray(value) || value.length > max) throw new InvalidPayload();
  return value;
}

/**
 * An http(s) URL without credentials. It is only ever put in a link or an
 * `<img>`: this server never requests it.
 */
function optionalUrl(value: unknown): string | null {
  const text = optionalText(value, URL_MAX_LENGTH);
  if (text === null) return null;
  let url: URL;
  try {
    url = new URL(text.trim());
  } catch {
    throw new InvalidPayload();
  }
  if ((url.protocol !== 'https:' && url.protocol !== 'http:') || url.username || url.password) throw new InvalidPayload();
  return url.href;
}

/** The name as it is stored, or null when it is not one visible line of text. */
export function normalizeWebhookName(value: unknown): string | null {
  if (typeof value !== 'string') return null;
  const name = value.trim();
  return name.length > 0 && name.length <= WEBHOOK_NAME_MAX_LENGTH && isVisibleSingleLine(name) ? name : null;
}

function parseCard(raw: unknown): WebhookCard {
  if (!isRecord(raw)) throw new InvalidPayload();
  const color = raw.color ?? null;
  if (color !== null && (typeof color !== 'number' || !Number.isInteger(color) || color < 0 || color > 0xffffff)) {
    throw new InvalidPayload();
  }
  const title = optionalText(raw.title, EMBED_LIMITS.title);
  const description = optionalText(raw.description, EMBED_LIMITS.description);
  const image = optionalUrl(optionalRecord(raw.image).url);
  const thumbnail = optionalUrl(optionalRecord(raw.thumbnail).url);
  const author = optionalText(optionalRecord(raw.author).name, EMBED_LIMITS.author);
  const footer = optionalText(optionalRecord(raw.footer).text, EMBED_LIMITS.footer);
  const fields = optionalList(raw.fields, EMBED_LIMITS.fields).map((field): EmbedField => {
    if (!isRecord(field)) throw new InvalidPayload();
    return {
      name: requiredText(field.name, EMBED_LIMITS.fieldName),
      value: requiredText(field.value, EMBED_LIMITS.fieldValue),
      inline: field.inline === true,
    };
  });
  if (!title && !description && !image && !thumbnail && !author && !footer && fields.length === 0) throw new InvalidPayload();
  return {
    embedType: 'webhook', provider: null, embedUrl: null, width: null, height: null,
    url: optionalUrl(raw.url) ?? '', title, description, image,
    color: color === null ? null : `#${color.toString(16).padStart(6, '0')}`,
    ...(author ? { author } : {}),
    ...(footer ? { footer } : {}),
    ...(thumbnail ? { thumbnail } : {}),
    ...(fields.length > 0 ? { fields } : {}),
  };
}

function cardTextLength(card: WebhookCard): number {
  return [card.title, card.description, card.author, card.footer, ...(card.fields ?? []).flatMap((f) => [f.name, f.value])]
    .reduce((sum, text) => sum + (text?.length ?? 0), 0);
}

function idList(value: unknown): string[] {
  const ids = optionalList(value, ALLOWED_MENTION_IDS_MAX);
  if (!ids.every((id): id is string => typeof id === 'string')) throw new InvalidPayload();
  return ids;
}

/**
 * Applies Discord's `allowed_mentions`. Clients read a `<@id>` token straight
 * from the text, so one the sender did not allow is broken with a zero-width
 * space. Role tokens keep their text and alert only through the returned ids,
 * and `@everyone` / `@here` never alert, whatever the sender allowed.
 */
function applyAllowedMentions(content: string, raw: unknown): { content: string; roleIds: string[] } {
  const given = raw !== undefined && raw !== null;
  const allowed = optionalRecord(raw);
  const parse = optionalList(allowed.parse, ALLOWED_MENTION_KINDS.length);
  if (!parse.every((kind) => ALLOWED_MENTION_KINDS.includes(kind))) throw new InvalidPayload();
  const users = idList(allowed.users);
  const roles = idList(allowed.roles);
  const roleIds = new Set<string>();
  const text = splitMentions(content).map((part) => {
    if (part.kind === 'text') return part.text;
    if (part.kind === 'role' && (!given || parse.includes('roles') || roles.includes(part.roleId))) roleIds.add(part.roleId);
    if (part.kind === 'user' && given && !parse.includes('users') && !users.includes(part.userId)) return `<@\u200b${part.userId}>`;
    return part.token;
  }).join('');
  return { content: text, roleIds: [...roleIds] };
}

/** The Discord webhook body as a post. `defaults` is the webhook's own name and avatar. */
export function parseWebhookPayload(body: unknown, defaults: WebhookIdentity): WebhookPayloadResult {
  try {
    if (!isRecord(body)) return { ok: false, code: 'invalid_body' };
    const sentName = optionalText(body.username, WEBHOOK_NAME_MAX_LENGTH);
    const name = sentName === null ? defaults.name : normalizeWebhookName(sentName);
    if (name === null) return { ok: false, code: 'invalid_body' };
    const avatar = optionalUrl(body.avatar_url) ?? defaults.avatar;

    if (body.content !== undefined && body.content !== null && typeof body.content !== 'string') return { ok: false, code: 'invalid_body' };
    const raw = body.content?.trim() ?? '';
    if (raw.length > MAX_MESSAGE_LENGTH) return { ok: false, code: 'content_too_long' };
    const mentions = applyAllowedMentions(raw, body.allowed_mentions);
    // Breaking a token adds a character.
    if (mentions.content.length > MAX_MESSAGE_LENGTH) return { ok: false, code: 'content_too_long' };

    const cards = optionalList(body.embeds, EMBED_LIMITS.count).map(parseCard);
    if (cards.reduce((sum, card) => sum + cardTextLength(card), 0) > EMBED_LIMITS.totalText) return { ok: false, code: 'invalid_body' };
    if (!mentions.content && cards.length === 0) return { ok: false, code: 'message_empty' };
    return { ok: true, post: { name, avatar, content: mentions.content || null, mentionRoleIds: mentions.roleIds, cards } };
  } catch (err) {
    if (err instanceof InvalidPayload) return { ok: false, code: 'invalid_body' };
    throw err;
  }
}

// ─── Slack ────────────────────────────────────────────────────────────────

const SLACK_COLORS: Readonly<Record<string, number>> = { good: 0x2eb886, warning: 0xdaa038, danger: 0xa30200 };

/** Slack's markup as the markdown messages use. `<!here>` and the like become plain text. */
function slackMarkup(text: string): string {
  return text
    .replace(/<(https?:\/\/[^\s|<>]+)\|([^<>]+)>/g, '[$2](<$1>)')
    .replace(/<!(channel|here|everyone)(?:\|[^<>]*)?>/g, '@$1')
    .replace(/(?<![\w*])\*(?=[^\s*])([^*\n]*[^\s*])\*(?![\w*])/g, '**$1**')
    .replace(/(?<![\w~])~(?=[^\s~])([^~\n]*[^\s~])~(?![\w~])/g, '~~$1~~');
}

/** Slack escapes `<`, `>` and `&`. An escaped `<@id>` is text in Slack, so it must not become a mention here. */
function slackUnescape(text: string): string {
  return text.replace(/&lt;@/g, '<@\u200b').replace(/&lt;/g, '<').replace(/&gt;/g, '>').replace(/&amp;/g, '&');
}

function slackText(text: string): string {
  // Odd parts are code, which keeps its characters.
  return text.split(/(```[\s\S]*?```|`[^`\n]+`)/)
    .map((part, i) => slackUnescape(i % 2 === 1 ? part : slackMarkup(part)))
    .join('');
}

/** The visible text of Block Kit blocks: `text`, `fields` and the text elements of a context block. */
function slackBlocksText(blocks: unknown): string {
  if (!Array.isArray(blocks)) return '';
  const lines: string[] = [];
  for (const block of blocks) {
    if (!isRecord(block)) continue;
    const items = [block.text, ...[block.fields, block.elements].flatMap((list): unknown[] => (Array.isArray(list) ? list : []))];
    for (const item of items) if (isRecord(item) && typeof item.text === 'string') lines.push(item.text);
  }
  return lines.join('\n');
}

/** Slack prefers the blocks and keeps `text` as their fallback, so only one of the two is shown. */
function slackBody(source: JsonRecord): string | null {
  const blocks = slackBlocksText(source.blocks);
  if (blocks) return blocks;
  if (source.text === undefined || source.text === null) return null;
  if (typeof source.text !== 'string') throw new InvalidPayload();
  return source.text;
}

function slackColor(color: unknown): number | undefined {
  if (typeof color !== 'string') return undefined;
  if (/^#?[a-f0-9]{6}$/i.test(color)) return parseInt(color.replace('#', ''), 16);
  return Object.hasOwn(SLACK_COLORS, color) ? SLACK_COLORS[color] : undefined;
}

/** Scalars become text: integrations send numbers as field values. */
function slackScalar(value: unknown): unknown {
  return typeof value === 'number' || typeof value === 'boolean' ? String(value) : typeof value === 'string' ? slackText(value) : value;
}

/** A legacy attachment as a Discord embed, or null when it shows nothing. */
function slackAttachment(raw: unknown): JsonRecord | null {
  if (!isRecord(raw)) throw new InvalidPayload();
  if (raw.pretext !== undefined && raw.pretext !== null && typeof raw.pretext !== 'string') throw new InvalidPayload();
  const text = [raw.pretext, slackBody(raw)].filter(Boolean).join('\n');
  const fields = optionalList(raw.fields, EMBED_LIMITS.fields).map((field) => {
    if (!isRecord(field)) throw new InvalidPayload();
    // Slack shows a field without a title or a value; a card field needs both.
    return { name: slackScalar(field.title) || '\u2013', value: slackScalar(field.value) || '\u2013', inline: field.short === true };
  });
  const shows = text || raw.title || fields.length > 0 || raw.image_url || raw.thumb_url || raw.author_name || raw.footer;
  const description = text ? slackText(text) : shows ? undefined : raw.fallback;
  if (!shows && !description) return null;
  return {
    title: raw.title, url: raw.title_link, description, fields, color: slackColor(raw.color),
    author: { name: raw.author_name }, footer: { text: raw.footer },
    image: { url: raw.image_url }, thumbnail: { url: raw.thumb_url },
  };
}

/** The Slack incoming-webhook body as a post, through the same checks and limits as Discord's. */
export function parseSlackPayload(body: unknown, defaults: WebhookIdentity): WebhookPayloadResult {
  try {
    if (!isRecord(body)) return { ok: false, code: 'invalid_body' };
    const text = slackBody(body);
    return parseWebhookPayload({
      content: text === null ? null : slackText(text),
      username: body.username,
      avatar_url: body.icon_url,
      embeds: optionalList(body.attachments, EMBED_LIMITS.count).map(slackAttachment).filter((card) => card !== null),
    }, defaults);
  } catch (err) {
    if (err instanceof InvalidPayload) return { ok: false, code: 'invalid_body' };
    throw err;
  }
}
