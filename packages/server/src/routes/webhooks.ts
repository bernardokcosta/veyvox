import path from 'node:path';
import type { FastifyInstance, FastifyReply, FastifyRequest } from 'fastify';
import { and, count, eq } from 'drizzle-orm';
import {
  MAX_MESSAGE_LENGTH,
  type ChannelWebhooksResponse,
  type CreateWebhookRequest,
  type Embed,
  type IssuedWebhookResponse,
  type MessageWithUser,
  type UpdateWebhookRequest,
} from '@veyvox/shared';
import { MAX_WEBHOOKS_PER_CHANNEL } from '@veyvox/shared/src/constants.js';
import { config } from '../config.js';
import { getDb, schema } from '../db/index.js';
import { pushSpaceMessage } from '../push/triggers.js';
import { authenticate } from '../utils/auth.js';
import { resolveEmbeds } from '../utils/embedResolver.js';
import { deleteAttachmentByFilename, deleteUnreferencedUploadFiles, resolveAvatarUpload } from '../utils/fileCleanup.js';
import { sendError } from '../utils/httpErrors.js';
import { freelyMentionableIds } from '../utils/massMentionGate.js';
import { computePermissions, PermissionBits } from '../utils/permissions.js';
import { sendRateLimit } from '../utils/rateLimits.js';
import { generateSnowflake } from '../utils/snowflake.js';
import { resizeProfileImage } from '../utils/thumbnail.js';
import { createTokenBucketLimit } from '../utils/tokenBucketLimit.js';
import { normalizeWebhookName, parseSlackPayload, parseWebhookPayload, type WebhookPost } from '../utils/webhookPayload.js';
import {
  findWebhookByToken,
  ISSUE_WEBHOOK_BITS,
  MANAGE_WEBHOOK_BITS,
  newWebhookToken,
  toChannelWebhook,
  webhookIssuerAllowed,
  type WebhookRow,
} from '../utils/webhooks.js';
import { connectionManager } from '../ws/handler.js';
import { hydrateChannelMessages } from './messages.js';

const COLLECTION = '/api/channels/:channelId/webhooks';
const ITEM = `${COLLECTION}/:id`;
const EXECUTE = '/api/webhooks/:id/:token';

/** Ten embeds of the longest text fit several times over. */
const EXECUTE_BODY_LIMIT = 128 * 1024;
/**
 * Requests to the execute routes from one address, good or bad: an
 * integration host may serve many webhooks, while someone guessing tokens is
 * held here.
 */
const EXECUTE_ADDRESS_LIMIT = { max: 120, timeWindow: 60_000 };
/** Messages through one webhook, wherever they come from: a burst of ten, then one every two seconds. */
export const WEBHOOK_MESSAGE_LIMIT = { capacity: 10, refillPerSecond: 0.5 } as const;
const MANAGE_LIMIT = { max: 30, timeWindow: 60_000 };

/** Named to the client when missing, in this order. */
const NAMED_BITS = ['VIEW_CHANNEL', 'MANAGE_WEBHOOKS', 'SEND_MESSAGES'] as const;

interface ChannelParams { channelId: string }
interface ItemParams extends ChannelParams { id: string }
interface ExecuteParams { id: string; token: string }

function findTextChannel(channelId: string): { id: string; spaceId: string } | null {
  const channel = getDb().select({ id: schema.channels.id, spaceId: schema.channels.spaceId, type: schema.channels.type })
    .from(schema.channels).where(eq(schema.channels.id, channelId)).get();
  return channel?.type === 'text' ? channel : null;
}

/** The space of a text channel in which the caller holds all of `bits`; null once a refusal was sent. */
function gate(request: FastifyRequest<{ Params: ChannelParams }>, reply: FastifyReply, bits: bigint): string | null {
  const channel = findTextChannel(request.params.channelId);
  if (!channel) {
    sendError(reply, 404, 'channel_not_found');
    return null;
  }
  const held = computePermissions(request.userId, channel.spaceId, channel.id);
  if ((held & PermissionBits.ADMINISTRATOR) !== 0n) return channel.spaceId;
  const missing = NAMED_BITS.find((name) => (bits & PermissionBits[name]) !== 0n && (held & PermissionBits[name]) === 0n);
  if (missing) {
    sendError(reply, 403, 'missing_permission', { permission: missing });
    return null;
  }
  return channel.spaceId;
}

/** A webhook is always addressed through its channel, whose permissions were just checked. */
function inChannel({ channelId, id }: ItemParams) {
  return and(eq(schema.webhooks.id, id), eq(schema.webhooks.channelId, channelId));
}

/** The upload becomes the webhook's file: no message can claim it any more, and it is cut to avatar size. */
async function claimAvatar(filename: string): Promise<void> {
  deleteAttachmentByFilename(filename);
  await resizeProfileImage(path.join(config.uploadDir, filename), 'avatar');
}

/** The message as Discord's API returns it, for an integration that asked to wait for it. */
function toDiscordMessage(message: MessageWithUser, webhookId: string): Record<string, unknown> {
  return {
    id: message.id, type: 0, channel_id: message.channelId, webhook_id: webhookId,
    author: { id: webhookId, username: message.user.displayName, avatar: null, discriminator: '0000', bot: true },
    content: message.content ?? '', timestamp: new Date(message.createdAt).toISOString(), edited_timestamp: null,
    tts: false, pinned: false, mention_everyone: false, mentions: [], mention_roles: message.mentionRoleIds ?? [], attachments: [],
    embeds: message.embeds.map((embed) => ({
      type: 'rich',
      ...(embed.title ? { title: embed.title } : {}),
      ...(embed.description ? { description: embed.description } : {}),
      ...(embed.url ? { url: embed.url } : {}),
      ...(embed.color ? { color: parseInt(embed.color.slice(1), 16) } : {}),
      ...(embed.fields ? { fields: embed.fields } : {}),
      ...(embed.author ? { author: { name: embed.author } } : {}),
      ...(embed.footer ? { footer: { text: embed.footer } } : {}),
      ...(embed.image ? { image: { url: embed.image } } : {}),
      ...(embed.thumbnail ? { thumbnail: { url: embed.thumbnail } } : {}),
    })),
  };
}

/** Stores the post as a message of its channel and tells everyone who can see it. */
function deliver(webhook: WebhookRow, spaceId: string, post: WebhookPost): MessageWithUser | null {
  const db = getDb();
  const messageId = generateSnowflake();
  const createdAt = Date.now();
  const embeds: Embed[] = post.cards.map((card, i) => ({ ...card, id: `${messageId}-${i}`, messageId, dmMessageId: null, createdAt }));
  // Only what any member may mention. A webhook has no permission of its own,
  // and its issuer's MENTION_EVERYONE is not lent to whoever holds the URL.
  const freely = post.mentionRoleIds.length > 0 ? freelyMentionableIds(spaceId) : new Set<string>();
  const row = db.transaction((tx) => {
    const message = tx.insert(schema.messages)
      .values({ id: messageId, channelId: webhook.channelId, userId: null, content: post.content, createdAt })
      .returning().get();
    tx.insert(schema.webhookMessages).values({
      messageId, webhookId: webhook.id, webhookName: webhook.name, name: post.name, avatar: post.avatar,
      mentionRoleIds: post.mentionRoleIds.filter((id) => freely.has(id)), embeds,
    }).run();
    return message;
  });
  const message = hydrateChannelMessages(webhook.channelId, [row])[0];
  if (!message) return null;
  connectionManager.sendToChannel(spaceId, webhook.channelId, { type: 'message_created', message });
  pushSpaceMessage(spaceId, webhook.channelId, message);
  setImmediate(() => {
    resolveEmbeds(messageId, post.content, webhook.channelId, false, spaceId, embeds).catch(() => {});
  });
  return message;
}

export async function webhookRoutes(app: FastifyInstance): Promise<void> {
  const messageLimit = createTokenBucketLimit(WEBHOOK_MESSAGE_LIMIT);

  // GET /api/channels/:channelId/webhooks - The channel's webhooks, without tokens
  app.get<{ Params: ChannelParams }>(COLLECTION, { preHandler: authenticate }, async (request, reply) => {
    const spaceId = gate(request, reply, MANAGE_WEBHOOK_BITS);
    if (!spaceId) return reply;
    const rows = getDb().select().from(schema.webhooks)
      .where(eq(schema.webhooks.channelId, request.params.channelId))
      .orderBy(schema.webhooks.createdAt, schema.webhooks.id).all();
    const body: ChannelWebhooksResponse = { webhooks: rows.map((row) => toChannelWebhook(row, spaceId)) };
    return reply.code(200).send(body);
  });

  // POST /api/channels/:channelId/webhooks - Create one; the only answer with its token
  app.post<{ Params: ChannelParams; Body: CreateWebhookRequest }>(COLLECTION, {
    preHandler: authenticate,
    config: { rateLimit: MANAGE_LIMIT },
  }, async (request, reply) => {
    const spaceId = gate(request, reply, ISSUE_WEBHOOK_BITS);
    if (!spaceId) return reply;
    const { channelId } = request.params;
    const { name: sentName, avatar: sentAvatar } = request.body ?? {};
    const name = normalizeWebhookName(sentName);
    if (name === null) return sendError(reply, 400, 'invalid_body');
    let avatar: string | null = null;
    if (sentAvatar !== undefined && sentAvatar !== null) {
      avatar = typeof sentAvatar === 'string' ? resolveAvatarUpload(sentAvatar, request.userId, null) : null;
      if (avatar === null) return sendError(reply, 400, 'avatar_url_invalid');
    }
    const db = getDb();
    const total = db.select({ n: count() }).from(schema.webhooks).where(eq(schema.webhooks.channelId, channelId)).get()?.n ?? 0;
    if (total >= MAX_WEBHOOKS_PER_CHANNEL) return sendError(reply, 409, 'webhook_limit_reached', { max: MAX_WEBHOOKS_PER_CHANNEL });

    const { token, tokenHash } = newWebhookToken();
    const row = db.insert(schema.webhooks).values({
      id: generateSnowflake(), channelId, issuerId: request.userId, name, avatar, tokenHash, createdAt: Date.now(),
    }).returning().get();
    if (avatar) await claimAvatar(avatar);
    const body: IssuedWebhookResponse = { webhook: toChannelWebhook(row, spaceId), token };
    return reply.header('Cache-Control', 'no-store').code(201).send(body);
  });

  // PATCH /api/channels/:channelId/webhooks/:id - Name and avatar; the URL stays
  app.patch<{ Params: ItemParams; Body: UpdateWebhookRequest }>(ITEM, {
    preHandler: authenticate,
    config: { rateLimit: MANAGE_LIMIT },
  }, async (request, reply) => {
    const spaceId = gate(request, reply, MANAGE_WEBHOOK_BITS);
    if (!spaceId) return reply;
    const db = getDb();
    const row = db.select().from(schema.webhooks).where(inChannel(request.params)).get();
    if (!row) return sendError(reply, 404, 'not_found');
    const { name: sentName, avatar: sentAvatar } = request.body ?? {};
    const name = sentName === undefined ? row.name : normalizeWebhookName(sentName);
    if (name === null) return sendError(reply, 400, 'invalid_body');
    let avatar = row.avatar;
    if (sentAvatar === null) {
      avatar = null;
    } else if (sentAvatar !== undefined) {
      avatar = typeof sentAvatar === 'string' ? resolveAvatarUpload(sentAvatar, request.userId, row.avatar) : null;
      if (avatar === null) return sendError(reply, 400, 'avatar_url_invalid');
    }
    const updated = db.update(schema.webhooks).set({ name, avatar }).where(inChannel(request.params)).returning().get();
    if (!updated) return sendError(reply, 404, 'not_found');
    if (avatar !== row.avatar) {
      if (avatar) await claimAvatar(avatar);
      // Kept while a message still shows it.
      if (row.avatar) deleteUnreferencedUploadFiles([row.avatar]);
    }
    return reply.code(200).send(toChannelWebhook(updated, spaceId));
  });

  // POST /api/channels/:channelId/webhooks/:id/rotate - A new token; the old URL stops at once
  app.post<{ Params: ItemParams }>(`${ITEM}/rotate`, {
    preHandler: authenticate,
    config: { rateLimit: MANAGE_LIMIT },
  }, async (request, reply) => {
    const spaceId = gate(request, reply, ISSUE_WEBHOOK_BITS);
    if (!spaceId) return reply;
    const { token, tokenHash } = newWebhookToken();
    const row = getDb().update(schema.webhooks).set({ tokenHash, issuerId: request.userId })
      .where(inChannel(request.params)).returning().get();
    if (!row) return sendError(reply, 404, 'not_found');
    const body: IssuedWebhookResponse = { webhook: toChannelWebhook(row, spaceId), token };
    return reply.header('Cache-Control', 'no-store').code(200).send(body);
  });

  // DELETE /api/channels/:channelId/webhooks/:id - Its messages stay
  app.delete<{ Params: ItemParams }>(ITEM, {
    preHandler: authenticate,
    config: { rateLimit: MANAGE_LIMIT },
  }, async (request, reply) => {
    if (!gate(request, reply, MANAGE_WEBHOOK_BITS)) return reply;
    const row = getDb().delete(schema.webhooks).where(inChannel(request.params)).returning().get();
    if (!row) return sendError(reply, 404, 'not_found');
    if (row.avatar) deleteUnreferencedUploadFiles([row.avatar]);
    return reply.code(200).send({ success: true });
  });

  /**
   * The execute routes read no cookie and no JWT: the token in the path is the
   * whole authority, so a page that makes a browser post here gains nothing
   * from who is signed in.
   */
  function execute(
    request: FastifyRequest<{ Params: ExecuteParams }>,
    reply: FastifyReply,
    parse: typeof parseWebhookPayload,
  ): MessageWithUser | null {
    const webhook = findWebhookByToken(request.params.id, request.params.token);
    if (!webhook) {
      sendError(reply, 404, 'not_found');
      return null;
    }
    const retryAfter = messageLimit.consume(webhook.id);
    if (retryAfter > 0) {
      sendRateLimit(reply, retryAfter);
      return null;
    }
    const channel = findTextChannel(webhook.channelId);
    if (!channel || !webhookIssuerAllowed(webhook, channel.spaceId)) {
      sendError(reply, 403, 'forbidden');
      return null;
    }
    const parsed = parse(request.body, webhook);
    if (!parsed.ok) {
      sendError(reply, 400, parsed.code, parsed.code === 'content_too_long' ? { max: MAX_MESSAGE_LENGTH } : undefined);
      return null;
    }
    const message = deliver(webhook, channel.spaceId, parsed.post);
    if (!message) sendError(reply, 500, 'internal_error');
    return message;
  }

  // POST /api/webhooks/:id/:token - Discord's webhook body
  app.post<{ Params: ExecuteParams; Querystring: { wait?: string } }>(EXECUTE, {
    bodyLimit: EXECUTE_BODY_LIMIT,
    config: { rateLimit: EXECUTE_ADDRESS_LIMIT },
  }, async (request, reply) => {
    const message = execute(request, reply, parseWebhookPayload);
    if (!message) return reply;
    if (request.query.wait !== 'true') return reply.code(204).send();
    return reply.code(200).send(toDiscordMessage(message, request.params.id));
  });

  // POST /api/webhooks/:id/:token/slack - Slack's incoming webhook body
  await app.register(async (slack) => {
    // Older Slack integrations post a form whose `payload` field is the JSON.
    // Registered here only, so no other route starts accepting forms.
    slack.addContentTypeParser('application/x-www-form-urlencoded', { parseAs: 'string' }, (_request, body, done) => {
      try {
        done(null, JSON.parse(new URLSearchParams(body.toString()).get('payload') ?? 'null'));
      } catch {
        done(null, null);
      }
    });
    slack.post<{ Params: ExecuteParams }>(`${EXECUTE}/slack`, {
      bodyLimit: EXECUTE_BODY_LIMIT,
      config: { rateLimit: EXECUTE_ADDRESS_LIMIT },
    }, async (request, reply) => {
      const message = execute(request, reply, parseSlackPayload);
      if (!message) return reply;
      return reply.code(200).type('text/plain').send('ok');
    });
  });
}
