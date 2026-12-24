import fs from 'node:fs';
import path from 'node:path';
import type { FastifyInstance, FastifyReply, FastifyRequest } from 'fastify';
import { eq } from 'drizzle-orm';
import { GAME_ID_PATTERN, GAME_PLUGIN_PERMISSIONS, type GamePluginPermission } from '@veyvox/shared/src/games.js';
import { isErrorCode } from '@veyvox/shared/src/errors.js';
import { PermissionBits } from '@veyvox/shared/src/permissions.js';
import { config } from '../config.js';
import { getDb, schema } from '../db/index.js';
import { GamePluginManager } from '../games/gamePluginManager.js';
import { GameProgressionError, readGameRanking } from '../games/gameProgression.js';
import { GamePluginError } from '../games/pluginTypes.js';
import { authenticate, requireAdmin } from '../utils/auth.js';
import { buildGameAssetCsp } from '../utils/csp.js';
import { createFixedWindowLimit } from '../utils/fixedWindowLimit.js';
import { sendError } from '../utils/httpErrors.js';
import { hasPermission, isBanned, isMember } from '../utils/permissions.js';
import { getPublicOrigin } from '../utils/publicOrigin.js';
import { sendRateLimit } from '../utils/rateLimits.js';
import { connectionManager } from '../ws/handler.js';

export interface GamesRoutesOptions {
  manager?: GamePluginManager;
}

const GAME_ASSET_MIMETYPES: Record<string, string> = {
  '.html': 'text/html; charset=utf-8',
  '.htm': 'text/html; charset=utf-8',
  '.js': 'application/javascript; charset=utf-8',
  '.mjs': 'application/javascript; charset=utf-8',
  '.css': 'text/css; charset=utf-8',
  '.json': 'application/json; charset=utf-8',
  '.wasm': 'application/wasm',
  '.svg': 'image/svg+xml',
  '.png': 'image/png',
  '.jpg': 'image/jpeg',
  '.jpeg': 'image/jpeg',
  '.webp': 'image/webp',
  '.gif': 'image/gif',
  '.avif': 'image/avif',
  '.ico': 'image/x-icon',
  '.woff': 'font/woff',
  '.woff2': 'font/woff2',
  '.ttf': 'font/ttf',
  '.otf': 'font/otf',
  '.mp3': 'audio/mpeg',
  '.ogg': 'audio/ogg',
  '.wav': 'audio/wav',
  '.opus': 'audio/opus',
  '.flac': 'audio/flac',
  '.aac': 'audio/aac',
  '.m4a': 'audio/mp4',
  '.webm': 'video/webm',
  '.mp4': 'video/mp4',
  '.txt': 'text/plain; charset=utf-8',
};

function mimeTypeForPath(filePath: string): string {
  const ext = path.extname(filePath).toLowerCase();
  return GAME_ASSET_MIMETYPES[ext] ?? 'application/octet-stream';
}

function resolveRequestOrigin(request: FastifyRequest): string {
  const host = request.host || request.headers.host;
  if (typeof host === 'string' && host.trim().length > 0) {
    try {
      const parsed = new URL(`${request.protocol}://${host.trim()}`);
      if (parsed.protocol === 'http:' || parsed.protocol === 'https:') {
        return parsed.origin;
      }
    } catch {
      // Fall back to configured public origin below.
    }
  }
  return getPublicOrigin();
}

function normalizeStringQuery(query: unknown): Record<string, string> {
  if (!query || typeof query !== 'object') return {};
  const result: Record<string, string> = {};
  for (const [key, value] of Object.entries(query as Record<string, unknown>)) {
    if (typeof value === 'string') {
      result[key] = value;
    }
  }
  return result;
}

function handleGameError(error: unknown, reply: FastifyReply) {
  if (error instanceof GamePluginError) {
    return sendError(reply, error.statusCode, error.code);
  }
  if (error instanceof GameProgressionError) {
    return sendError(reply, 400, 'invalid_body');
  }
  if (error instanceof Error && isErrorCode(error.message)) {
    return sendError(reply, 400, error.message);
  }
  throw error;
}

function isVoiceChannelAccessible(channelId: string, userId: string): { spaceId: string } | null {
  const channel = getDb()
    .select()
    .from(schema.channels)
    .where(eq(schema.channels.id, channelId))
    .get();
  if (
    !channel ||
    channel.type !== 'voice' ||
    !isMember(channel.spaceId, userId) ||
    isBanned(channel.spaceId, userId) ||
    !hasPermission(userId, channel.spaceId, PermissionBits.VIEW_CHANNEL, channelId) ||
    !hasPermission(userId, channel.spaceId, PermissionBits.CONNECT, channelId)
  ) {
    return null;
  }
  return { spaceId: channel.spaceId };
}

function isEligibleSpaceHuman(spaceId: string, userId: string): boolean {
  const user = getDb().select().from(schema.users).where(eq(schema.users.id, userId)).get();
  return (
    !!user &&
    !user.isDeleted &&
    !user.isBot &&
    isMember(spaceId, userId) &&
    !isBanned(spaceId, userId)
  );
}

function voiceGate(channelId: string, userId: string, reply: FastifyReply): { spaceId: string } | null {
  const access = isVoiceChannelAccessible(channelId, userId);
  if (!access) {
    sendError(reply, 403, 'channel_not_found');
    return null;
  }
  const user = getDb().select().from(schema.users).where(eq(schema.users.id, userId)).get();
  if (!user || user.isDeleted || user.isBot) {
    sendError(reply, 403, 'forbidden');
    return null;
  }
  if (
    connectionManager.getUserRoom(userId)?.roomId !== channelId ||
    connectionManager.getVoiceWs(userId)?.readyState !== 1
  ) {
    sendError(reply, 403, 'game_voice_required');
    return null;
  }
  return access;
}

function broadcastAllSpacesGamesUpdated(): void {
  const spaces = getDb().select({ id: schema.spaces.id }).from(schema.spaces).all();
  for (const space of spaces) {
    connectionManager.sendToSpace(space.id, { type: 'space_games_updated', spaceId: space.id });
  }
}

function sendStaticFile(
  filePath: string,
  reply: FastifyReply,
  headers: Record<string, string>,
): FastifyReply {
  let stat: fs.Stats;
  try {
    stat = fs.statSync(filePath);
  } catch {
    return sendError(reply, 404, 'file_not_found');
  }
  if (!stat.isFile()) {
    return sendError(reply, 404, 'file_not_found');
  }

  for (const [name, value] of Object.entries(headers)) {
    reply.header(name, value);
  }
  reply.header('Content-Type', mimeTypeForPath(filePath));
  reply.header('Content-Length', stat.size);
  return reply.send(fs.createReadStream(filePath));
}

export async function gamesRoutes(
  app: FastifyInstance,
  options?: GamesRoutesOptions,
): Promise<void> {
  const manager =
    options?.manager ??
    new GamePluginManager({
      dataDir: config.games.dataDir,
      defaultJunoManifestUrl: config.games.defaultJunoManifestUrl,
      defaultJolfManifestUrl: config.games.defaultJolfManifestUrl,
      autoUpdateIntervalMs: config.games.autoUpdateIntervalMs,
      allowLoopbackDev: config.games.allowLoopbackDev,
      isolation: config.games.isolation,
      memoryMb: config.games.memoryMb,
      getChannelSpaceId: (channelId) =>
        getDb()
          .select({ spaceId: schema.channels.spaceId })
          .from(schema.channels)
          .where(eq(schema.channels.id, channelId))
          .get()?.spaceId ?? null,
      isUserInVoice: (channelId, userId) =>
        connectionManager.getUserRoom(userId)?.roomId === channelId &&
        isVoiceChannelAccessible(channelId, userId) !== null,
      notifyChannel: (channelId, gameId, roomId, roomListChanged) => {
        const channel = getDb()
          .select({ spaceId: schema.channels.spaceId })
          .from(schema.channels)
          .where(eq(schema.channels.id, channelId))
          .get();
        if (channel) {
          connectionManager.sendToChannel(channel.spaceId, channelId, {
            type: 'game_updated',
            channelId,
            gameId,
            roomId,
            ...(roomListChanged !== undefined ? { roomListChanged } : {}),
          });
        }
      },
      onRoomClosed: (channelId, gameId, roomId) => {
        connectionManager.closeVoiceGameRoom(channelId, { gameId, roomId });
      },
      onGamesChanged: broadcastAllSpacesGamesUpdated,
      log: {
        info: (message, meta) => app.log.info(meta ?? {}, message),
        warn: (message, meta) => app.log.warn(meta ?? {}, message),
        error: (message, meta) => app.log.error(meta ?? {}, message),
      },
    });

  connectionManager.setGameRoomLookup((channelId, room) =>
    manager.findRoom(channelId, room.gameId, room.roomId),
  );

  if (!options?.manager) {
    void manager.boot().catch((err: unknown) => {
      app.log.error({ err }, 'GamePluginManager boot failed');
    });
  }

  app.addHook('onClose', async () => {
    await manager.dispose();
  });

  const creates = createFixedWindowLimit({ max: 5, windowMs: 60_000 });
  const actions = createFixedWindowLimit({ max: 60, windowMs: 60_000 });

  // ─── Instance Admin Routes ──────────────────────────────────────────────────

  app.get('/api/admin/games', { preHandler: [authenticate, requireAdmin] }, async () => {
    return { games: manager.listInstalledGames() };
  });

  // Shows what a game asks for before anything of it is downloaded.
  app.post<{ Body: { manifestUrl: string } }>(
    '/api/admin/games/preview',
    {
      preHandler: [authenticate, requireAdmin],
      schema: {
        body: {
          type: 'object',
          required: ['manifestUrl'],
          additionalProperties: false,
          properties: {
            manifestUrl: { type: 'string', minLength: 1, maxLength: 2048 },
          },
        },
      },
    },
    async (request, reply) => {
      try {
        return { preview: await manager.previewInstall(request.body.manifestUrl) };
      } catch (error) {
        return handleGameError(error, reply);
      }
    },
  );

  app.post<{ Body: { manifestUrl: string; manifestHash?: string } }>(
    '/api/admin/games',
    {
      preHandler: [authenticate, requireAdmin],
      schema: {
        body: {
          type: 'object',
          required: ['manifestUrl'],
          additionalProperties: false,
          properties: {
            manifestUrl: { type: 'string', minLength: 1, maxLength: 2048 },
            manifestHash: { type: 'string', pattern: '^[a-f0-9]{64}$' },
          },
        },
      },
    },
    async (request, reply) => {
      try {
        const game = await manager.installFromManifest(request.body.manifestUrl, request.body.manifestHash);
        broadcastAllSpacesGamesUpdated();
        return reply.code(201).send({ game });
      } catch (error) {
        return handleGameError(error, reply);
      }
    },
  );

  app.patch<{
    Params: { gameId: string };
    Body: { autoUpdate?: boolean; enabledByDefault?: boolean; disabled?: boolean };
  }>(
    '/api/admin/games/:gameId',
    {
      preHandler: [authenticate, requireAdmin],
      schema: {
        body: {
          type: 'object',
          additionalProperties: false,
          properties: {
            autoUpdate: { type: 'boolean' },
            enabledByDefault: { type: 'boolean' },
            disabled: { type: 'boolean' },
          },
        },
      },
    },
    async (request, reply) => {
      const { gameId } = request.params;
      if (!GAME_ID_PATTERN.test(gameId)) {
        return sendError(reply, 404, 'game_not_found');
      }
      const { autoUpdate, enabledByDefault, disabled } = request.body;
      if (autoUpdate === undefined && enabledByDefault === undefined && disabled === undefined) {
        return sendError(reply, 400, 'no_fields_to_update');
      }
      try {
        const game = await manager.updateGameSettings(gameId, request.body);
        if (enabledByDefault !== undefined || disabled !== undefined) {
          broadcastAllSpacesGamesUpdated();
        }
        return { game };
      } catch (error) {
        return handleGameError(error, reply);
      }
    },
  );

  app.post<{ Params: { gameId: string }; Body: { permissions?: GamePluginPermission[] } | null }>(
    '/api/admin/games/:gameId/update',
    {
      preHandler: [authenticate, requireAdmin],
      schema: {
        body: {
          type: ['object', 'null'],
          additionalProperties: false,
          properties: {
            permissions: {
              type: 'array',
              maxItems: GAME_PLUGIN_PERMISSIONS.length,
              items: { type: 'string', enum: [...GAME_PLUGIN_PERMISSIONS] },
            },
          },
        },
      },
    },
    async (request, reply) => {
      const { gameId } = request.params;
      if (!GAME_ID_PATTERN.test(gameId)) {
        return sendError(reply, 404, 'game_not_found');
      }
      try {
        const game = await manager.updateGame(gameId, request.body?.permissions);
        broadcastAllSpacesGamesUpdated();
        return { game };
      } catch (error) {
        return handleGameError(error, reply);
      }
    },
  );

  app.post<{ Params: { gameId: string } }>(
    '/api/admin/games/:gameId/rollback',
    { preHandler: [authenticate, requireAdmin] },
    async (request, reply) => {
      const { gameId } = request.params;
      if (!GAME_ID_PATTERN.test(gameId)) {
        return sendError(reply, 404, 'game_not_found');
      }
      try {
        const game = await manager.rollbackGame(gameId);
        broadcastAllSpacesGamesUpdated();
        return { game };
      } catch (error) {
        return handleGameError(error, reply);
      }
    },
  );

  app.delete<{ Params: { gameId: string } }>(
    '/api/admin/games/:gameId',
    { preHandler: [authenticate, requireAdmin] },
    async (request, reply) => {
      const { gameId } = request.params;
      if (!GAME_ID_PATTERN.test(gameId)) {
        return sendError(reply, 404, 'game_not_found');
      }
      try {
        await manager.removeGame(gameId);
        broadcastAllSpacesGamesUpdated();
        return reply.code(204).send();
      } catch (error) {
        return handleGameError(error, reply);
      }
    },
  );

  // ─── Space Admin Routes ─────────────────────────────────────────────────────

  app.get<{ Params: { spaceId: string } }>(
    '/api/spaces/:spaceId/games',
    { preHandler: authenticate },
    async (request, reply) => {
      const { spaceId } = request.params;
      if (
        !isMember(spaceId, request.userId) ||
        !hasPermission(request.userId, spaceId, PermissionBits.MANAGE_SPACE)
      ) {
        return sendError(reply, 403, 'forbidden');
      }
      return { games: manager.listSpaceGames(spaceId) };
    },
  );

  app.patch<{ Params: { spaceId: string; gameId: string }; Body: { enabled: boolean } }>(
    '/api/spaces/:spaceId/games/:gameId',
    {
      preHandler: authenticate,
      schema: {
        body: {
          type: 'object',
          required: ['enabled'],
          additionalProperties: false,
          properties: {
            enabled: { type: 'boolean' },
          },
        },
      },
    },
    async (request, reply) => {
      const { spaceId, gameId } = request.params;
      if (
        !isMember(spaceId, request.userId) ||
        !hasPermission(request.userId, spaceId, PermissionBits.MANAGE_SPACE)
      ) {
        return sendError(reply, 403, 'forbidden');
      }
      if (!GAME_ID_PATTERN.test(gameId)) {
        return sendError(reply, 404, 'game_not_found');
      }
      try {
        const game = manager.setSpaceGameEnabled(spaceId, gameId, request.body.enabled);
        connectionManager.sendToSpace(spaceId, { type: 'space_games_updated', spaceId });
        return { game };
      } catch (error) {
        return handleGameError(error, reply);
      }
    },
  );

  // ─── Space Member Routes ────────────────────────────────────────────────────

  app.get<{ Params: { spaceId: string } }>(
    '/api/spaces/:spaceId/games/available',
    { preHandler: authenticate },
    async (request, reply) => {
      const { spaceId } = request.params;
      if (!isEligibleSpaceHuman(spaceId, request.userId)) {
        return sendError(reply, 403, 'forbidden');
      }
      return { games: manager.listAvailableGamesForSpace(spaceId) };
    },
  );

  app.get<{
    Params: { spaceId: string; gameId: string };
    Querystring: { limit?: number; offset?: number };
  }>(
    '/api/spaces/:spaceId/games/:gameId/ranking',
    {
      preHandler: authenticate,
      preValidation: async (request, reply) => {
        if (Object.keys(request.query).some((key) => key !== 'limit' && key !== 'offset')) {
          return sendError(reply, 400, 'invalid_body');
        }
      },
      schema: {
        querystring: {
          type: 'object',
          additionalProperties: false,
          properties: {
            limit: { type: 'integer', minimum: 1, maximum: 50 },
            offset: { type: 'integer', minimum: 0, maximum: 1_000_000 },
          },
        },
      },
    },
    async (request, reply) => {
      const { spaceId, gameId } = request.params;
      if (!GAME_ID_PATTERN.test(gameId)) {
        return sendError(reply, 404, 'game_not_found');
      }
      if (!isEligibleSpaceHuman(spaceId, request.userId)) {
        return sendError(reply, 403, 'forbidden');
      }
      reply.header('Cache-Control', 'no-store');
      try {
        return readGameRanking(gameId, spaceId, request.userId, {
          limit: request.query.limit ?? 25,
          offset: request.query.offset ?? 0,
        });
      } catch (error) {
        return handleGameError(error, reply);
      }
    },
  );

  // ─── Voice Channel Game Room Routes ─────────────────────────────────────────

  app.get<{ Params: { channelId: string } }>(
    '/api/channels/:channelId/games',
    { preHandler: authenticate },
    async (request, reply) => {
      const { channelId } = request.params;
      const access = voiceGate(channelId, request.userId, reply);
      if (!access) return;
      reply.header('Cache-Control', 'no-store');
      return { rooms: await manager.listChannelRooms(channelId) };
    },
  );

  app.post<{ Params: { channelId: string; gameId: string }; Body: unknown }>(
    '/api/channels/:channelId/games/:gameId/rooms',
    {
      preHandler: authenticate,
      bodyLimit: 8192,
    },
    async (request, reply) => {
      const { channelId, gameId } = request.params;
      const access = voiceGate(channelId, request.userId, reply);
      if (!access) return;
      if (!GAME_ID_PATTERN.test(gameId)) {
        return sendError(reply, 404, 'game_not_found');
      }
      if (!manager.getInstalledGame(gameId)) {
        return sendError(reply, 404, 'game_not_found');
      }
      if (!manager.isGameEnabledInSpace(access.spaceId, gameId)) {
        return sendError(reply, 403, 'game_disabled');
      }
      const createWait = creates.consumeAll([request.userId]);
      if (createWait > 0) return sendRateLimit(reply, createWait);
      reply.header('Cache-Control', 'no-store');
      try {
        const created = await manager.createRoom(
          channelId,
          gameId,
          request.userId,
          request.body ?? {},
          normalizeStringQuery(request.query),
        );
        return reply.code(201).send(created);
      } catch (error) {
        return handleGameError(error, reply);
      }
    },
  );

  app.get<{ Params: { channelId: string; gameId: string; roomId: string } }>(
    '/api/channels/:channelId/games/:gameId/rooms/:roomId',
    {
      preHandler: authenticate,
      config: { rateLimit: { max: 1000, timeWindow: '1 minute' } },
    },
    async (request, reply) => {
      const { channelId, gameId, roomId } = request.params;
      const access = voiceGate(channelId, request.userId, reply);
      if (!access) return;
      if (!GAME_ID_PATTERN.test(gameId)) {
        return sendError(reply, 404, 'game_not_found');
      }
      reply.header('Cache-Control', 'no-store');
      try {
        return await manager.readRoom(
          channelId,
          gameId,
          roomId,
          request.userId,
          normalizeStringQuery(request.query),
        );
      } catch (error) {
        return handleGameError(error, reply);
      }
    },
  );

  app.post<{ Params: { channelId: string; gameId: string; roomId: string }; Body: unknown }>(
    '/api/channels/:channelId/games/:gameId/rooms/:roomId',
    {
      preHandler: authenticate,
      bodyLimit: 8192,
    },
    async (request, reply) => {
      const { channelId, gameId, roomId } = request.params;
      const access = voiceGate(channelId, request.userId, reply);
      if (!access) return;
      if (!GAME_ID_PATTERN.test(gameId)) {
        return sendError(reply, 404, 'game_not_found');
      }
      const actionWait = actions.consumeAll([request.userId]);
      if (actionWait > 0) return sendRateLimit(reply, actionWait);
      reply.header('Cache-Control', 'no-store');
      try {
        return await manager.commandRoom(
          channelId,
          gameId,
          roomId,
          request.userId,
          request.body ?? {},
          normalizeStringQuery(request.query),
        );
      } catch (error) {
        return handleGameError(error, reply);
      }
    },
  );

  // ─── Versioned Static Asset & Media Routes ──────────────────────────────────

  app.get<{ Params: { gameId: string; version: string; '*': string } }>(
    '/api/games/:gameId/v/:version/assets/*',
    async (request, reply) => {
      const { gameId, version } = request.params;
      const relativePath = request.params['*'];
      if (!GAME_ID_PATTERN.test(gameId)) {
        return sendError(reply, 404, 'file_not_found');
      }
      const resolvedPath = manager.resolveAssetPath(gameId, version, relativePath);
      if (!resolvedPath) {
        return sendError(reply, 404, 'file_not_found');
      }
      const origin = resolveRequestOrigin(request);
      const isHtml = resolvedPath.toLowerCase().endsWith('.html');
      return sendStaticFile(resolvedPath, reply, {
        'Content-Security-Policy': buildGameAssetCsp(origin),
        'X-Frame-Options': 'SAMEORIGIN',
        'Cache-Control': isHtml ? 'no-cache' : 'public, max-age=31536000, immutable',
        'X-Content-Type-Options': 'nosniff',
        'Cross-Origin-Resource-Policy': 'cross-origin',
        'Access-Control-Allow-Origin': '*',
      });
    },
  );

  app.get<{ Params: { gameId: string } }>('/api/games/:gameId/icon', async (request, reply) => {
    const { gameId } = request.params;
    if (!GAME_ID_PATTERN.test(gameId)) {
      return sendError(reply, 404, 'file_not_found');
    }
    const resolvedPath = manager.resolveIconPath(gameId);
    if (!resolvedPath) {
      return sendError(reply, 404, 'file_not_found');
    }
    return sendStaticFile(resolvedPath, reply, {
      'Cache-Control': 'no-cache',
      'X-Content-Type-Options': 'nosniff',
      'Cross-Origin-Resource-Policy': 'cross-origin',
    });
  });

  app.get<{ Params: { gameId: string } }>('/api/games/:gameId/cover', async (request, reply) => {
    const { gameId } = request.params;
    if (!GAME_ID_PATTERN.test(gameId)) {
      return sendError(reply, 404, 'file_not_found');
    }
    const resolvedPath = manager.resolveCoverPath(gameId);
    if (!resolvedPath) {
      return sendError(reply, 404, 'file_not_found');
    }
    return sendStaticFile(resolvedPath, reply, {
      'Cache-Control': 'no-cache',
      'X-Content-Type-Options': 'nosniff',
      'Cross-Origin-Resource-Policy': 'cross-origin',
    });
  });
}
