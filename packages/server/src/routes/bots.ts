import type { FastifyInstance, FastifyReply, FastifyRequest } from 'fastify';
import { and, eq, inArray, sql } from 'drizzle-orm';
import { getDb, schema } from '../db/index.js';
import { authenticate } from '../utils/auth.js';
import { sendError } from '../utils/httpErrors.js';
import { tombstoneUser, collectProfileBroadcastTargetIds } from '../utils/userDeletion.js';
import { deleteUnreferencedUploadFiles, deleteAttachmentByFilename, resolveAvatarUpload } from '../utils/fileCleanup.js';
import { connectionManager } from '../ws/handler.js';
import { generateSnowflake } from '../utils/snowflake.js';
import { BOT_NAME_MAX_LENGTH, BOT_NAME_MIN_LENGTH, MAX_BOTS_PER_USER, PROFILE_BIO_MAX_LENGTH } from '@veyvox/shared/src/constants.js';
import {
  BOT_TOKEN_NAME_MAX_LENGTH,
  MAX_BOT_TOKENS_PER_BOT,
  countBotTokens,
  issueBotToken,
  listBotTokens,
  revokeAllBotTokens,
  revokeBotToken,
} from '../utils/botTokens.js';
import path from 'node:path';
import { config } from '../config.js';
import { resizeProfileImage } from '../utils/thumbnail.js';
import { sanitizeUser } from '../utils/sanitize.js';
import { BOT_ACTIVITY_NAME_MAX_LENGTH, normalizeBotActivity, parseStoredBotActivity, serializeBotActivity } from '../utils/botActivity.js';
import { applyStoredBotActivity } from '../ws/presence.js';
import type {
  AddBotToSpaceRequest,
  BotSearchResult,
  BotSummary,
  BotTokensResponse,
  CreateBotTokenRequest,
  CreateBotTokenResponse,
  UpdateBotRequest,
  UpdateBotResponse,
} from '@veyvox/shared';
import { computePermissions, hasPermission, isBanned, isMember, isSpaceOwner, PermissionBits } from '../utils/permissions.js';
import { addBotToSpace, announceSpaceRolesChanged, removeUserFromSpace } from '../utils/spaceMembership.js';
import { parseRequestedPermissions, renameManagedBotRoles, storedRequestedPermissions } from '../utils/botRoles.js';
import { permissionsToString, roleBitsChangeRefusal, type HeldBitsRefusal } from '@veyvox/shared/src/permissions.js';

/** Not a bcrypt hash, so password login is impossible. */
const BOT_PASSWORD_MARKER = '!bot';
const BOT_NAME_RE = /^[a-z0-9_]+$/;
/** Bounds of the invite search string: a username is 5-32 characters, so nothing outside can match. */
const BOT_SEARCH_MIN_QUERY = 2;
const BOT_SEARCH_MAX_QUERY = 32;

/** Same palette as registration (routes/auth.ts). */
const AVATAR_COLORS = ['mint', 'sky', 'lavender', 'coral', 'rose', 'teal', 'amber'] as const;

function toSummary(row: typeof schema.users.$inferSelect): BotSummary {
  return {
    id: row.id,
    username: row.username,
    displayName: row.displayName,
    avatarColor: row.avatarColor,
    avatar: row.avatar,
    bio: row.bio,
    activity: parseStoredBotActivity(row.botActivity),
    requestedPermissions: permissionsToString(storedRequestedPermissions(row.botRequestedPermissions)),
    createdAt: row.createdAt,
  };
}

function findOwnedBot(ownerId: string, botId: string) {
  return getDb().select().from(schema.users).where(and(
    eq(schema.users.id, botId),
    eq(schema.users.botOwnerId, ownerId),
    eq(schema.users.isBot, 1),
    eq(schema.users.isDeleted, 0),
  )).get();
}

/**
 * The bots a space manager here may add to a space or take out of one: a
 * live local bot, regardless of its owner. A space manager needs no consent.
 */
const spaceBotCondition = and(
  eq(schema.users.isBot, 1),
  eq(schema.users.isDeleted, 0),
);

function findSpaceBot(botId: string) {
  return getDb().select().from(schema.users).where(and(eq(schema.users.id, botId), spaceBotCondition)).get();
}

/** Each bit set in `bits`, one by one. */
function bitsOf(bits: bigint): bigint[] {
  const out: bigint[] = [];
  for (let rest = bits; rest !== 0n; rest &= rest - 1n) out.push(rest & -rest);
  return out;
}

/**
 * What a manager grants a bot added to a space, out of the bot's requested
 * permissions (bots.md, "Permissions on invite"). Omitted: every requested
 * bit the manager may hand out (held-bits rule). Sent: exactly those bits,
 * which must all be requested and held. Answers the bits, or the refusal.
 */
function grantedBotPermissions(
  requested: bigint,
  held: bigint,
  sent: unknown,
): { bits: bigint } | { status: 400 | 403; code: 'permissions_invalid' | 'bot_permissions_not_requested' | HeldBitsRefusal } {
  if (sent === undefined) {
    let bits = 0n;
    for (const bit of bitsOf(requested)) {
      if (roleBitsChangeRefusal(held, 0n, bit) === null) bits |= bit;
    }
    return { bits };
  }
  const bits = parseRequestedPermissions(sent);
  if (bits === null) return { status: 400, code: 'permissions_invalid' };
  if ((bits & ~requested) !== 0n) return { status: 400, code: 'bot_permissions_not_requested' };
  const refusal = roleBitsChangeRefusal(held, 0n, bits);
  if (refusal) return { status: 403, code: refusal };
  return { bits };
}

/**
 * Bot management for the owning human. Bots are ordinary `users` rows with
 * `is_bot = 1`; they authenticate with `bsb_` tokens issued here (utils/botTokens.ts).
 */
export async function botRoutes(app: FastifyInstance): Promise<void> {
  // Real human authority is shared by bot management and space invite/removal.
  const requireHuman = async (request: FastifyRequest, reply: FastifyReply) => {
    const caller = getDb().select({ isBot: schema.users.isBot })
      .from(schema.users).where(eq(schema.users.id, request.userId)).get();
    if (!caller || caller.isBot === 1) {
      return sendError(reply, 403, 'bots_native_only');
    }
  };
  const pre = [authenticate, requireHuman];
  const rateLimit = { rateLimit: { max: 5, timeWindow: '15 minutes' } };

  app.get('/api/bots', { preHandler: pre }, async (request, reply) => {
    const rows = getDb().select().from(schema.users).where(and(
      eq(schema.users.botOwnerId, request.userId),
      eq(schema.users.isBot, 1),
      eq(schema.users.isDeleted, 0),
    )).orderBy(schema.users.createdAt).all();
    return reply.send({ bots: rows.map(toSummary) });
  });

  // Bots of this instance a manager can invite. A plain directory by username
  // substring; what a bot does in the space stays with the bot's own code.
  app.get<{ Querystring: { q?: unknown } }>('/api/bots/search', {
    preHandler: [authenticate],
    config: { rateLimit: { max: 60, timeWindow: '1 minute' } },
  }, async (request, reply) => {
    const q = typeof request.query?.q === 'string' ? request.query.q.trim() : '';
    if (q.length < BOT_SEARCH_MIN_QUERY || q.length > BOT_SEARCH_MAX_QUERY) return reply.send({ bots: [] });
    // A `%` or `_` typed by the person is a literal character, not a wildcard.
    const pattern = `%${q.replace(/[!%_]/g, '!$&')}%`;
    const rows = getDb().select().from(schema.users).where(and(
      spaceBotCondition,
      eq(schema.users.discoverable, 1),
      sql`${schema.users.username} LIKE ${pattern} ESCAPE '!'`,
    )).orderBy(schema.users.username).limit(25).all();
    const ownerIds = [...new Set(rows.flatMap((r) => (r.botOwnerId === null ? [] : [r.botOwnerId])))];
    // An owner is named only while they are a visible person: a deleted or non-discoverable owner stays private.
    const ownerNames = new Map<string, string>();
    if (ownerIds.length > 0) {
      const owners = getDb().select({ id: schema.users.id, username: schema.users.username }).from(schema.users).where(and(
        inArray(schema.users.id, ownerIds),
        eq(schema.users.isDeleted, 0),
        eq(schema.users.discoverable, 1),
      )).all();
      for (const owner of owners) ownerNames.set(owner.id, owner.username);
    }
    const result: BotSearchResult[] = rows.map((r) => ({
      ...toSummary(r),
      ownerUsername: (r.botOwnerId === null ? undefined : ownerNames.get(r.botOwnerId)) ?? null,
    }));
    return reply.send({ bots: result });
  });

  app.post<{ Body: { name?: unknown } }>('/api/bots', {
    preHandler: pre,
    config: rateLimit,
  }, async (request, reply) => {
    const db = getDb();
    const raw = typeof request.body?.name === 'string' ? request.body.name.trim() : '';
    // Bot names carry no required suffix: the BOT badge marks bots everywhere.
    const username = raw.toLowerCase();
    if (username.length < BOT_NAME_MIN_LENGTH || username.length > BOT_NAME_MAX_LENGTH || !BOT_NAME_RE.test(username)) {
      return sendError(reply, 400, 'bot_name_invalid', { min: BOT_NAME_MIN_LENGTH, max: BOT_NAME_MAX_LENGTH });
    }

    const owned = db.select({ n: sql<number>`count(*)` }).from(schema.users).where(and(
      eq(schema.users.botOwnerId, request.userId),
      eq(schema.users.isBot, 1),
      eq(schema.users.isDeleted, 0),
    )).get();
    if ((owned?.n ?? 0) >= MAX_BOTS_PER_USER) {
      return sendError(reply, 400, 'bot_limit_reached', { max: MAX_BOTS_PER_USER });
    }

    const id = generateSnowflake();
    try {
      db.insert(schema.users).values({
        id,
        username,
        displayName: username,
        passwordHash: BOT_PASSWORD_MARKER,
        avatarColor: AVATAR_COLORS[Math.floor(Math.random() * AVATAR_COLORS.length)],
        isBot: 1,
        botOwnerId: request.userId,
        discoverable: 1,
        createdAt: Date.now(),
      }).run();
    } catch (err) {
      if (err instanceof Error && err.message.includes('UNIQUE')) {
        return sendError(reply, 409, 'username_taken');
      }
      throw err;
    }

    const bot = db.select().from(schema.users).where(eq(schema.users.id, id)).get();
    if (!bot) return sendError(reply, 500, 'internal_error');
    const { token } = issueBotToken(id, null);
    return reply.code(201).send({ bot: toSummary(bot), token });
  });


  app.patch<{ Params: { id: string }; Body: UpdateBotRequest }>('/api/bots/:id', {
    preHandler: pre,
    config: { rateLimit: { max: 20, timeWindow: '15 minutes' } },
  }, async (request, reply) => {
    const db = getDb();
    const bot = findOwnedBot(request.userId, request.params.id);
    if (!bot) return sendError(reply, 404, 'bot_not_found');

    const { displayName, avatar, bio, activity, requestedPermissions } = request.body ?? {};
    const update: {
      displayName?: string;
      avatar?: string | null;
      bio?: string | null;
      botActivity?: string | null;
      botRequestedPermissions?: string | null;
    } = {};

    // Keep the existing immutable login handle; only the display name changes.
    if (displayName !== undefined) {
      const trimmed = typeof displayName === 'string' ? displayName.trim() : '';
      if (trimmed.length === 0) {
        return sendError(reply, 400, 'display_name_empty');
      }
      if (trimmed.length > BOT_NAME_MAX_LENGTH) {
        return sendError(reply, 400, 'display_name_too_long', { max: BOT_NAME_MAX_LENGTH });
      }
      update.displayName = trimmed;
    }

    let newAvatar: string | null | undefined;
    if (avatar !== undefined) {
      if (avatar === null) {
        newAvatar = null;
      } else if (typeof avatar === 'string') {
        newAvatar = resolveAvatarUpload(avatar, request.userId, bot.avatar);
        if (newAvatar === null) return sendError(reply, 400, 'avatar_url_invalid');
      } else {
        return sendError(reply, 400, 'avatar_url_invalid');
      }
      update.avatar = newAvatar;
    }

    if (bio !== undefined) {
      // As a person's bio (PATCH /api/users/@me): anything but text clears it.
      const trimmed = typeof bio === 'string' ? bio.trim() : '';
      if (trimmed.length > PROFILE_BIO_MAX_LENGTH) {
        return sendError(reply, 400, 'bio_too_long', { max: PROFILE_BIO_MAX_LENGTH });
      }
      update.bio = trimmed.length > 0 ? trimmed : null;
    }

    // The stored activity is restored on the bot's next local connection.
    let newActivity: string | null | undefined;
    if (activity !== undefined) {
      if (activity === null) {
        newActivity = null;
      } else {
        const normalized = normalizeBotActivity(activity);
        if (!normalized) return sendError(reply, 400, 'bot_activity_invalid', { max: BOT_ACTIVITY_NAME_MAX_LENGTH });
        newActivity = serializeBotActivity(normalized);
      }
      update.botActivity = newActivity;
    }

    // What the bot asks for when a manager adds it to a space. Roles already
    // created keep their bits: a change applies to the next addition.
    if (requestedPermissions !== undefined) {
      const bits = parseRequestedPermissions(requestedPermissions);
      if (bits === null) return sendError(reply, 400, 'bot_permissions_invalid');
      update.botRequestedPermissions = bits === 0n ? null : permissionsToString(bits);
    }

    if (Object.keys(update).length === 0) {
      return sendError(reply, 400, 'no_fields_to_update');
    }

    // Monotonic: a receiver ignores a profile version that is not newer.
    const profileUpdatedAt = Math.max(Date.now(), (bot.profileUpdatedAt ?? 0) + 1);
    db.update(schema.users).set({ ...update, profileUpdatedAt }).where(eq(schema.users.id, bot.id)).run();

    if (newAvatar !== undefined && bot.avatar && bot.avatar !== newAvatar && !bot.avatar.startsWith('http')) {
      deleteUnreferencedUploadFiles([bot.avatar]);
    }
    if (typeof newAvatar === 'string' && newAvatar !== bot.avatar) {
      // The upload's attachment record is redundant once users.avatar holds it,
      // and must go: a message could otherwise still claim the file.
      deleteAttachmentByFilename(newAvatar);
      await resizeProfileImage(path.join(config.uploadDir, newAvatar), 'avatar');
    }

    const updated = db.select().from(schema.users).where(eq(schema.users.id, bot.id)).get();
    if (!updated) return sendError(reply, 500, 'internal_error');

    const targets = collectProfileBroadcastTargetIds(bot.id);
    targets.add(bot.id);
    for (const uid of targets) {
      connectionManager.sendToUser(uid, { type: 'user_updated' as const, user: sanitizeUser(updated, uid === bot.id) });
    }
    // Only a change of the status itself touches the live activity: saving the
    // name or the "About" must not wipe a status the bot code set.
    if (newActivity !== undefined && newActivity !== bot.botActivity) {
      applyStoredBotActivity(bot.id, parseStoredBotActivity(newActivity));
    }
    // The bot's managed roles carry its name.
    if (update.displayName !== undefined && update.displayName !== bot.displayName) {
      for (const spaceId of renameManagedBotRoles(updated)) announceSpaceRolesChanged(spaceId, []);
    }

    const response: UpdateBotResponse = { bot: toSummary(updated) };
    return reply.send(response);
  });

  // Spaces the caller may add the bot to (MANAGE_SPACE), plus every space the
  // bot already sits in — a manager may have invited it without the owner.
  app.get<{ Params: { id: string } }>('/api/bots/:id/spaces', { preHandler: pre }, async (request, reply) => {
    const bot = findOwnedBot(request.userId, request.params.id);
    if (!bot) return sendError(reply, 404, 'bot_not_found');
    const db = getDb();
    const mine = db.select({ id: schema.spaces.id, name: schema.spaces.name, icon: schema.spaces.icon })
      .from(schema.spaceMembers)
      .innerJoin(schema.spaces, eq(schema.spaceMembers.spaceId, schema.spaces.id))
      .where(eq(schema.spaceMembers.userId, request.userId))
      .all();
    const botSpaces = db.select({ id: schema.spaces.id, name: schema.spaces.name, icon: schema.spaces.icon })
      .from(schema.spaceMembers)
      .innerJoin(schema.spaces, eq(schema.spaceMembers.spaceId, schema.spaces.id))
      .where(eq(schema.spaceMembers.userId, bot.id))
      .all();
    const botSpaceIds = new Set(botSpaces.map(s => s.id));
    // Spaces the caller may add the bot to, plus every space the bot already
    // sits in: a manager may invite the bot without its owner taking part, so
    // the owner's oversight must not stop at their own manageable spaces.
    const rows = new Map(
      mine
        .filter(s => hasPermission(request.userId, s.id, PermissionBits.MANAGE_SPACE))
        .map(s => [s.id, { id: s.id, name: s.name, icon: s.icon, botIsMember: botSpaceIds.has(s.id) }] as const),
    );
    for (const s of botSpaces) {
      if (!rows.has(s.id)) rows.set(s.id, { id: s.id, name: s.name, icon: s.icon, botIsMember: true });
    }
    return reply.send({ spaces: [...rows.values()] });
  });

  // A space manager brings a bot into a space they manage. Same result as the
  // bot joining by invite, without handing out a code.
  app.post<{ Params: { id: string }; Body: Partial<Record<keyof AddBotToSpaceRequest, unknown>> }>('/api/bots/:id/spaces', {
    preHandler: pre,
    config: { rateLimit: { max: 30, timeWindow: '15 minutes' } },
  }, async (request, reply) => {
    // Any space manager may bring a bot in; the bot's owner does not take
    // part (no consent round-trip).
    const bot = findSpaceBot(request.params.id);
    if (!bot) return sendError(reply, 404, 'bot_not_found');
    const spaceId = typeof request.body?.spaceId === 'string' ? request.body.spaceId : '';
    if (!spaceId) {
      return sendError(reply, 400, 'validation_failed', { field: 'spaceId', reason: 'is required' });
    }
    const space = getDb().select({ id: schema.spaces.id }).from(schema.spaces)
      .where(eq(schema.spaces.id, spaceId)).get();
    if (!space) return sendError(reply, 404, 'space_not_found');
    if (!hasPermission(request.userId, spaceId, PermissionBits.MANAGE_SPACE)) {
      return sendError(reply, 403, 'missing_permission', { permission: 'MANAGE_SPACE' });
    }
    if (isBanned(spaceId, bot.id)) return sendError(reply, 403, 'user_banned');
    if (isMember(spaceId, bot.id)) return sendError(reply, 409, 'already_member');
    // MANAGE_SPACE is enough to create the bot's role: what it carries is
    // limited to what the bot asked for and what the manager holds.
    const grant = grantedBotPermissions(
      storedRequestedPermissions(bot.botRequestedPermissions),
      computePermissions(request.userId, spaceId),
      request.body?.permissions,
    );
    if ('code' in grant) return sendError(reply, grant.status, grant.code);
    addBotToSpace(spaceId, bot, grant.bits);
    return reply.send({ success: true });
  });

  // The counterpart of the add above: the bot's owner or a space manager takes the bot out.
  app.delete<{ Params: { id: string; spaceId: string } }>('/api/bots/:id/spaces/:spaceId', {
    preHandler: pre,
    config: { rateLimit: { max: 30, timeWindow: '15 minutes' } },
  }, async (request, reply) => {
    // The owner may take their bot out of any space; a space manager may
    // take any bot out of a space they manage.
    const bot = findSpaceBot(request.params.id);
    if (!bot) return sendError(reply, 404, 'bot_not_found');
    const { spaceId } = request.params;
    const space = getDb().select({ id: schema.spaces.id }).from(schema.spaces)
      .where(eq(schema.spaces.id, spaceId)).get();
    if (!space) return sendError(reply, 404, 'space_not_found');
    const byBotOwner = bot.botOwnerId === request.userId;
    if (!byBotOwner && !hasPermission(request.userId, spaceId, PermissionBits.MANAGE_SPACE)) {
      return sendError(reply, 403, 'missing_permission', { permission: 'MANAGE_SPACE' });
    }
    if (!isMember(spaceId, bot.id)) return sendError(reply, 404, 'member_not_found');
    if (isSpaceOwner(spaceId, bot.id)) return sendError(reply, 400, 'cannot_target_owner');
    removeUserFromSpace(spaceId, bot.id);
    return reply.send({ success: true });
  });

  app.post<{ Params: { id: string } }>('/api/bots/:id/token', {
    preHandler: pre,
    config: rateLimit,
  }, async (request, reply) => {
    const bot = findOwnedBot(request.userId, request.params.id);
    if (!bot) return sendError(reply, 404, 'bot_not_found');
    // Every earlier token ends: the `bsb_` tokens are deleted, and an old JWT
    // is revoked the way a password change revokes sessions.
    revokeAllBotTokens(bot.id);
    getDb().update(schema.users).set({ passwordChangedAt: Date.now() })
      .where(eq(schema.users.id, bot.id)).run();
    connectionManager.forceDisconnectUser(bot.id);
    const { token } = issueBotToken(bot.id, null);
    return reply.send({ token });
  });

  // ── Tokens of one bot ────────────────────────────────────────────────────
  // `POST /token` above is the full cut-off (every token of this bot).
  // These add and remove single tokens, so a leaked one can go without
  // restarting the rest of the bot's processes.
  const tokenRoutesLimit = { rateLimit: { max: 30, timeWindow: '15 minutes' } };

  app.get<{ Params: { id: string } }>('/api/bots/:id/tokens', {
    preHandler: pre,
    config: tokenRoutesLimit,
  }, async (request, reply) => {
    const bot = findOwnedBot(request.userId, request.params.id);
    if (!bot) return sendError(reply, 404, 'bot_not_found');
    const tokens = listBotTokens(bot.id);
    const body: BotTokensResponse = { tokens, legacy: tokens.length === 0 };
    return reply.send(body);
  });

  app.post<{ Params: { id: string }; Body: CreateBotTokenRequest }>('/api/bots/:id/tokens', {
    preHandler: pre,
    config: rateLimit,
  }, async (request, reply) => {
    const bot = findOwnedBot(request.userId, request.params.id);
    if (!bot) return sendError(reply, 404, 'bot_not_found');

    const rawName = request.body?.name;
    let name: string | null = null;
    if (rawName !== undefined) {
      const trimmed = typeof rawName === 'string' ? rawName.trim() : '';
      if (trimmed.length < 1 || trimmed.length > BOT_TOKEN_NAME_MAX_LENGTH) {
        return sendError(reply, 400, 'bot_token_name_invalid', { max: BOT_TOKEN_NAME_MAX_LENGTH });
      }
      name = trimmed;
    }

    const held = countBotTokens(bot.id);
    if (held >= MAX_BOT_TOKENS_PER_BOT) {
      return sendError(reply, 400, 'bot_token_limit_reached', { max: MAX_BOT_TOKENS_PER_BOT });
    }
    const issued = issueBotToken(bot.id, name);
    // The first new token retires the old 10-year JWT (isRetiredLegacyBotJwt):
    // the sockets that logged in with it end now, not at their next reconnect.
    if (held === 0) connectionManager.forceDisconnectUser(bot.id);
    const body: CreateBotTokenResponse = {
      id: issued.id,
      name: issued.name,
      createdAt: issued.createdAt,
      lastUsedAt: null,
      token: issued.token,
    };
    return reply.code(201).send(body);
  });

  app.delete<{ Params: { id: string; tokenId: string } }>('/api/bots/:id/tokens/:tokenId', {
    preHandler: pre,
    config: tokenRoutesLimit,
  }, async (request, reply) => {
    const bot = findOwnedBot(request.userId, request.params.id);
    if (!bot) return sendError(reply, 404, 'bot_not_found');
    if (!revokeBotToken(bot.id, request.params.tokenId)) return sendError(reply, 404, 'bot_token_not_found');
    // Without this the bot would fall back to "holds no token" and its old
    // 10-year JWT would work again. The last revoke ends every JWT issued so far.
    if (countBotTokens(bot.id) === 0) {
      getDb().update(schema.users).set({ passwordChangedAt: Date.now() }).where(eq(schema.users.id, bot.id)).run();
    }
    // A socket does not remember which token let it in: all of the bot's
    // sockets end, and the processes that hold another token reconnect.
    connectionManager.forceDisconnectUser(bot.id);
    return reply.send({ success: true });
  });

  app.delete<{ Params: { id: string } }>('/api/bots/:id', {
    preHandler: pre,
  }, async (request, reply) => {
    const bot = findOwnedBot(request.userId, request.params.id);
    if (!bot) return sendError(reply, 404, 'bot_not_found');
    const files = tombstoneUser(bot.id);
    connectionManager.forceDisconnectUser(bot.id);
    deleteUnreferencedUploadFiles(files);
    return reply.send({ success: true });
  });
}
