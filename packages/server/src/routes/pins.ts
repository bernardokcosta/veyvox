import type { FastifyInstance, FastifyReply } from 'fastify';
import { and, count, eq, inArray, sql } from 'drizzle-orm';
import { getDb, schema } from '../db/index.js';
import { authenticate } from '../utils/auth.js';
import { hasPermission, getChannelSpaceId, isDeadOneOnOne, isDmMember, PermissionBits } from '../utils/permissions.js';
import { connectionManager } from '../ws/handler.js';
import { sendError } from '../utils/httpErrors.js';
import { consumePin, sendRateLimit } from '../utils/rateLimits.js';
import { generateSnowflake } from '../utils/snowflake.js';
import { accountAuthor, loadMessageAuthors } from '../utils/messageAuthors.js';
import { dmSystemContent } from '../utils/dmSystemMessages.js';
import { channelSystemContent } from '@veyvox/shared/src/channelSystemEvents.js';
import { buildMessageWithUser } from './messages.js';
import { buildDmMessageWithUser } from './dm.js';
import { MAX_PINS_PER_CHANNEL, type PinnedMessage, type PinsResponse, type PinWithMessage } from '@veyvox/shared';

type ChannelPinRow = typeof schema.pinnedMessages.$inferSelect;
type DmPinRow = typeof schema.dmPinnedMessages.$inferSelect;
type AttachmentRow = typeof schema.attachments.$inferSelect;

/** Both kinds go on the wire alike: `channelId` is the text channel's id or the DM's. */
function toPinnedMessage(row: ChannelPinRow | DmPinRow): PinnedMessage {
  return {
    id: row.id,
    channelId: 'dmChannelId' in row ? row.dmChannelId : row.channelId,
    messageId: row.messageId,
    pinnedById: row.pinnedById,
    createdAt: row.createdAt,
  };
}

function groupAttachments(rows: AttachmentRow[], keyOf: (row: AttachmentRow) => string | null): Map<string, AttachmentRow[]> {
  const map = new Map<string, AttachmentRow[]>();
  for (const row of rows) {
    const key = keyOf(row) ?? '';
    const list = map.get(key);
    if (list) list.push(row);
    else map.set(key, [row]);
  }
  return map;
}

/**
 * Light hydration for pin previews: author + attachments, no link previews (no
 * network; a webhook's own cards come with its author), no reactions, no reply chains. A pin whose message row is gone
 * (deleted-message sweep pending) hydrates to null rather than 404ing the
 * whole list.
 */
function hydratePins(rows: ChannelPinRow[]): PinWithMessage[] {
  if (rows.length === 0) return [];
  const db = getDb();
  const messageIds = rows.map((r) => r.messageId);
  const messageRows = db.select().from(schema.messages).where(inArray(schema.messages.id, messageIds)).all();
  const messageMap = new Map(messageRows.map((m) => [m.id, m]));
  const authors = loadMessageAuthors(messageRows);
  const attachments = groupAttachments(
    db.select().from(schema.attachments).where(inArray(schema.attachments.messageId, messageIds)).all(),
    (a) => a.messageId,
  );
  return rows.map((row) => {
    const message = messageMap.get(row.messageId);
    const author = message && authors.get(message.id);
    return {
      ...toPinnedMessage(row),
      message: message && author ? buildMessageWithUser(message, author, attachments.get(message.id) ?? []) : null,
    };
  });
}

/** `hydratePins` for a DM's pins. */
function hydrateDmPins(rows: DmPinRow[]): PinWithMessage[] {
  if (rows.length === 0) return [];
  const db = getDb();
  const messageIds = rows.map((r) => r.messageId);
  const messageRows = db.select().from(schema.dmMessages).where(inArray(schema.dmMessages.id, messageIds)).all();
  const messageMap = new Map(messageRows.map((m) => [m.id, m]));
  const userIds = [...new Set(messageRows.map((m) => m.userId))];
  const userMap = new Map(
    (userIds.length > 0 ? db.select().from(schema.users).where(inArray(schema.users.id, userIds)).all() : [])
      .map((u) => [u.id, u]),
  );
  const attachments = groupAttachments(
    db.select().from(schema.attachments).where(inArray(schema.attachments.dmMessageId, messageIds)).all(),
    (a) => a.dmMessageId,
  );
  return rows.map((row) => {
    const message = messageMap.get(row.messageId);
    const author = message && userMap.get(message.userId);
    return {
      ...toPinnedMessage(row),
      message: message && author ? buildDmMessageWithUser(message, author, attachments.get(message.id) ?? []) : null,
    };
  });
}

function channelGate(channelId: string): { spaceId: string } | null {
  const spaceId = getChannelSpaceId(channelId);
  if (!spaceId) return null;
  const channel = getDb().select().from(schema.channels).where(eq(schema.channels.id, channelId)).get();
  if (!channel || channel.type !== 'text') return null;
  return { spaceId };
}

/**
 * Who may change a DM's pins: whoever may write in it, the rule of
 * `checkDmMessageCreate` (a member, and not in a 1-on-1 whose partner was
 * deleted). False when it answered with the refusal.
 */
function dmWriteGate(reply: FastifyReply, dmChannelId: string, userId: string): boolean {
  if (!isDmMember(dmChannelId, userId)) {
    sendError(reply, 403, 'not_dm_member');
    return false;
  }
  if (isDeadOneOnOne(dmChannelId, userId)) {
    sendError(reply, 403, 'recipient_deleted');
    return false;
  }
  return true;
}

type PinTarget = { channelId: string; dmChannelId: null } | { channelId: null; dmChannelId: string };

function pinsSeenAt(userId: string, target: PinTarget): number | null {
  const column = target.channelId !== null ? schema.pinReadStates.channelId : schema.pinReadStates.dmChannelId;
  return getDb().select({ seenAt: schema.pinReadStates.seenAt }).from(schema.pinReadStates)
    .where(and(eq(schema.pinReadStates.userId, userId), eq(column, target.channelId ?? target.dmChannelId)))
    .get()?.seenAt ?? null;
}

/**
 * Records that the caller has seen the pins of `target` made up to
 * `body.seenAt`, and tells their sessions. The client names the newest pin it
 * showed, so a pin made meanwhile stays unseen. The stored time only moves
 * forward, and never past the present.
 */
function ackPins(reply: FastifyReply, userId: string, target: PinTarget, body: { seenAt?: unknown } | undefined): FastifyReply {
  const seenAt = body?.seenAt;
  if (typeof seenAt !== 'number' || !Number.isSafeInteger(seenAt) || seenAt < 0) {
    return sendError(reply, 400, 'validation_failed');
  }
  const stored = Math.max(pinsSeenAt(userId, target) ?? 0, Math.min(seenAt, Date.now()));
  getDb().insert(schema.pinReadStates)
    .values({ userId, ...target, seenAt: stored })
    .onConflictDoUpdate({
      target: [target.channelId !== null ? schema.pinReadStates.channelId : schema.pinReadStates.dmChannelId, schema.pinReadStates.userId],
      set: { seenAt: sql`excluded.seen_at` },
    })
    .run();
  connectionManager.sendToUser(userId, { type: 'pins_ack', channelId: target.channelId ?? target.dmChannelId, seenAt: stored });
  return reply.code(200).send({ seenAt: stored });
}

export async function pinRoutes(app: FastifyInstance): Promise<void> {
  // GET /api/channels/:id/pins - List a text channel's pins, oldest first.
  app.get<{ Params: { id: string } }>('/api/channels/:id/pins', {
    preHandler: authenticate,
  }, async (request, reply) => {
    const { id } = request.params;
    const gate = channelGate(id);
    if (!gate) {
      return sendError(reply, 404, 'channel_not_found');
    }
    if (!hasPermission(request.userId, gate.spaceId, PermissionBits.VIEW_CHANNEL | PermissionBits.READ_MESSAGE_HISTORY, id)) {
      return sendError(reply, 403, 'missing_permission', { permission: 'VIEW_CHANNEL or READ_MESSAGE_HISTORY' });
    }
    const rows = getDb().select().from(schema.pinnedMessages)
      .where(eq(schema.pinnedMessages.channelId, id))
      .orderBy(schema.pinnedMessages.createdAt, schema.pinnedMessages.id)
      .all();
    return reply.code(200).send({
      pins: hydratePins(rows),
      seenAt: pinsSeenAt(request.userId, { channelId: id, dmChannelId: null }),
    } satisfies PinsResponse);
  });

  // POST /api/channels/:id/pins - Pin a message. MANAGE_MESSAGES. Idempotent:
  // pinning an already-pinned message returns the existing pin.
  app.post<{ Params: { id: string }; Body: { messageId?: unknown } }>('/api/channels/:id/pins', {
    preHandler: authenticate,
  }, async (request, reply) => {
    const { id } = request.params;
    const gate = channelGate(id);
    if (!gate) {
      return sendError(reply, 404, 'channel_not_found');
    }
    if (!hasPermission(request.userId, gate.spaceId, PermissionBits.MANAGE_MESSAGES, id)) {
      return sendError(reply, 403, 'missing_permission', { permission: 'MANAGE_MESSAGES' });
    }
    const messageId = typeof request.body?.messageId === 'string' ? request.body.messageId : '';
    const db = getDb();
    const message = db.select().from(schema.messages)
      .where(and(eq(schema.messages.id, messageId), eq(schema.messages.channelId, id))).get();
    if (!message) {
      return sendError(reply, 404, 'message_not_found');
    }
    const existing = db.select().from(schema.pinnedMessages)
      .where(eq(schema.pinnedMessages.messageId, messageId)).get();
    if (existing) {
      return reply.code(200).send({ pin: toPinnedMessage(existing) });
    }
    if (message.type === 'system') {
      return sendError(reply, 400, 'validation_failed');
    }
    const total = db.select({ total: count() }).from(schema.pinnedMessages)
      .where(eq(schema.pinnedMessages.channelId, id)).get()?.total ?? 0;
    if (total >= MAX_PINS_PER_CHANNEL) {
      return sendError(reply, 409, 'pin_limit_reached', { max: MAX_PINS_PER_CHANNEL });
    }
    const actor = db.select().from(schema.users).where(eq(schema.users.id, request.userId)).get();
    if (!actor) {
      return sendError(reply, 401, 'unauthorized');
    }
    const retryAfter = consumePin(request.userId);
    if (retryAfter > 0) {
      return sendRateLimit(reply, retryAfter);
    }
    const row: ChannelPinRow = {
      id: generateSnowflake(),
      channelId: id,
      messageId,
      pinnedById: request.userId,
      createdAt: Date.now(),
    };
    const notice = db.transaction((tx) => {
      tx.insert(schema.pinnedMessages).values(row).run();
      return tx.insert(schema.messages).values({
        id: generateSnowflake(),
        channelId: id,
        userId: request.userId,
        type: 'system',
        content: channelSystemContent({ event: 'message_pinned', messageId }),
        createdAt: row.createdAt,
      }).returning().get();
    });
    connectionManager.sendToChannel(gate.spaceId, id, {
      type: 'message_pinned',
      channelId: id,
      messageId,
      pinnedById: request.userId,
      createdAt: row.createdAt,
      systemMessage: buildMessageWithUser(notice, accountAuthor(actor), []),
    });
    return reply.code(201).send({ pin: toPinnedMessage(row) });
  });

  // DELETE /api/channels/:id/pins/:messageId - Unpin. The pinner themself, or MANAGE_MESSAGES.
  app.delete<{ Params: { id: string; messageId: string } }>('/api/channels/:id/pins/:messageId', {
    preHandler: authenticate,
  }, async (request, reply) => {
    const { id, messageId } = request.params;
    const gate = channelGate(id);
    if (!gate) {
      return sendError(reply, 404, 'channel_not_found');
    }
    const db = getDb();
    const pin = db.select().from(schema.pinnedMessages)
      .where(and(eq(schema.pinnedMessages.channelId, id), eq(schema.pinnedMessages.messageId, messageId))).get();
    if (!pin) {
      return sendError(reply, 404, 'pin_not_found');
    }
    const isPinner = pin.pinnedById !== null && pin.pinnedById === request.userId;
    if (!isPinner && !hasPermission(request.userId, gate.spaceId, PermissionBits.MANAGE_MESSAGES, id)) {
      return sendError(reply, 403, 'missing_permission', { permission: 'MANAGE_MESSAGES' });
    }
    db.delete(schema.pinnedMessages).where(eq(schema.pinnedMessages.id, pin.id)).run();
    connectionManager.sendToChannel(gate.spaceId, id, {
      type: 'message_unpinned',
      channelId: id,
      messageId,
    });
    return reply.code(200).send({ success: true });
  });

  // POST /api/channels/:id/pins/ack - The caller saw the pins made up to `seenAt`.
  app.post<{ Params: { id: string }; Body: { seenAt?: unknown } }>('/api/channels/:id/pins/ack', {
    preHandler: authenticate,
  }, async (request, reply) => {
    const { id } = request.params;
    const gate = channelGate(id);
    if (!gate) {
      return sendError(reply, 404, 'channel_not_found');
    }
    if (!hasPermission(request.userId, gate.spaceId, PermissionBits.VIEW_CHANNEL | PermissionBits.READ_MESSAGE_HISTORY, id)) {
      return sendError(reply, 403, 'missing_permission', { permission: 'VIEW_CHANNEL or READ_MESSAGE_HISTORY' });
    }
    return ackPins(reply, request.userId, { channelId: id, dmChannelId: null }, request.body);
  });

  // GET /api/dm/:id/pins - List a DM's pins, oldest first. Any member.
  app.get<{ Params: { id: string } }>('/api/dm/:id/pins', {
    preHandler: authenticate,
  }, async (request, reply) => {
    const { id } = request.params;
    if (!isDmMember(id, request.userId)) {
      return sendError(reply, 403, 'not_dm_member');
    }
    const rows = getDb().select().from(schema.dmPinnedMessages)
      .where(eq(schema.dmPinnedMessages.dmChannelId, id))
      .orderBy(schema.dmPinnedMessages.createdAt, schema.dmPinnedMessages.id)
      .all();
    return reply.code(200).send({
      pins: hydrateDmPins(rows),
      seenAt: pinsSeenAt(request.userId, { channelId: null, dmChannelId: id }),
    } satisfies PinsResponse);
  });

  // POST /api/dm/:id/pins - Pin a message. Any member who may write there. Idempotent.
  app.post<{ Params: { id: string }; Body: { messageId?: unknown } }>('/api/dm/:id/pins', {
    preHandler: authenticate,
  }, async (request, reply) => {
    const { id } = request.params;
    if (!dmWriteGate(reply, id, request.userId)) return reply;
    const messageId = typeof request.body?.messageId === 'string' ? request.body.messageId : '';
    const db = getDb();
    const message = db.select().from(schema.dmMessages)
      .where(and(eq(schema.dmMessages.id, messageId), eq(schema.dmMessages.dmChannelId, id))).get();
    if (!message) {
      return sendError(reply, 404, 'message_not_found');
    }
    if (message.type === 'system') {
      return sendError(reply, 400, 'validation_failed');
    }
    const existing = db.select().from(schema.dmPinnedMessages)
      .where(eq(schema.dmPinnedMessages.messageId, messageId)).get();
    if (existing) {
      return reply.code(200).send({ pin: toPinnedMessage(existing) });
    }
    const total = db.select({ total: count() }).from(schema.dmPinnedMessages)
      .where(eq(schema.dmPinnedMessages.dmChannelId, id)).get()?.total ?? 0;
    if (total >= MAX_PINS_PER_CHANNEL) {
      return sendError(reply, 409, 'pin_limit_reached', { max: MAX_PINS_PER_CHANNEL });
    }
    const actor = db.select().from(schema.users).where(eq(schema.users.id, request.userId)).get();
    if (!actor) {
      return sendError(reply, 401, 'unauthorized');
    }
    const retryAfter = consumePin(request.userId);
    if (retryAfter > 0) {
      return sendRateLimit(reply, retryAfter);
    }
    const row: DmPinRow = {
      id: generateSnowflake(),
      dmChannelId: id,
      messageId,
      pinnedById: request.userId,
      createdAt: Date.now(),
    };
    const notice = db.transaction((tx) => {
      tx.insert(schema.dmPinnedMessages).values(row).run();
      const systemRow = tx.insert(schema.dmMessages).values({
        id: generateSnowflake(),
        dmChannelId: id,
        userId: request.userId,
        type: 'system',
        content: dmSystemContent({ event: 'message_pinned', messageId }),
        createdAt: row.createdAt,
      }).returning().get();
      tx.insert(schema.dmPinNotices).values({ messageId: systemRow.id }).run();
      return systemRow;
    });
    // Not `broadcastDmMessage`: a pin does not reopen a DM someone closed.
    connectionManager.sendToDmMembers(id, {
      type: 'message_pinned',
      channelId: id,
      messageId,
      pinnedById: request.userId,
      createdAt: row.createdAt,
      systemMessage: buildDmMessageWithUser(notice, actor, []),
    });
    return reply.code(201).send({ pin: toPinnedMessage(row) });
  });

  // DELETE /api/dm/:id/pins/:messageId - Unpin. Any member who may write there.
  app.delete<{ Params: { id: string; messageId: string } }>('/api/dm/:id/pins/:messageId', {
    preHandler: authenticate,
  }, async (request, reply) => {
    const { id, messageId } = request.params;
    if (!dmWriteGate(reply, id, request.userId)) return reply;
    const removed = getDb().delete(schema.dmPinnedMessages)
      .where(and(eq(schema.dmPinnedMessages.dmChannelId, id), eq(schema.dmPinnedMessages.messageId, messageId))).run();
    if (removed.changes === 0) {
      return sendError(reply, 404, 'pin_not_found');
    }
    connectionManager.sendToDmMembers(id, {
      type: 'message_unpinned',
      channelId: id,
      messageId,
    });
    return reply.code(200).send({ success: true });
  });

  // POST /api/dm/:id/pins/ack - The caller saw the pins made up to `seenAt`.
  app.post<{ Params: { id: string }; Body: { seenAt?: unknown } }>('/api/dm/:id/pins/ack', {
    preHandler: authenticate,
  }, async (request, reply) => {
    const { id } = request.params;
    if (!isDmMember(id, request.userId)) {
      return sendError(reply, 403, 'not_dm_member');
    }
    return ackPins(reply, request.userId, { channelId: null, dmChannelId: id }, request.body);
  });
}
