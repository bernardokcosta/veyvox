import bcrypt from 'bcryptjs';
import jwt from 'jsonwebtoken';
import { eq } from 'drizzle-orm';
import { config } from '../config.js';
import { getDb, schema } from '../db/index.js';
import type { FastifyRequest, FastifyReply } from 'fastify';
import type { ErrorCode } from '@veyvox/shared/src/errors';
import { isBotTokenString, isRetiredLegacyBotJwt, verifyBotToken } from './botTokens.js';

export async function hashPassword(password: string): Promise<string> {
  return bcrypt.hash(password, config.passwordHashCost);
}

export async function verifyPassword(password: string, hash: string): Promise<boolean> {
  return bcrypt.compare(password, hash);
}

export interface JwtPayload {
  userId: string;
  username: string;
  iat?: number;
  /** Set on a verified token; `signJwt` derives it from its lifetime. */
  exp?: number;
}

export function signJwt(payload: Omit<JwtPayload, 'exp'>, opts?: { expiresIn?: string }): string {
  const options: jwt.SignOptions = {
    expiresIn: (opts?.expiresIn ?? config.jwtExpiresIn) as unknown as jwt.SignOptions['expiresIn'],
  };
  return jwt.sign({ ...payload, iat: payload.iat ?? Date.now() / 1000 }, config.jwtSecret, options);
}

export function verifyJwt(token: string): JwtPayload {
  const decoded: unknown = jwt.verify(token, config.jwtSecret, { algorithms: ['HS256'] });
  if (!decoded || typeof decoded !== 'object'
      || !('userId' in decoded) || typeof decoded.userId !== 'string' || !decoded.userId
      || !('username' in decoded) || typeof decoded.username !== 'string' || !decoded.username
      || !('iat' in decoded) || typeof decoded.iat !== 'number' || !Number.isFinite(decoded.iat) || decoded.iat <= 0
      || !('exp' in decoded) || typeof decoded.exp !== 'number' || !Number.isFinite(decoded.exp) || decoded.exp <= decoded.iat) {
    throw new Error('Invalid session claims');
  }
  return { userId: decoded.userId, username: decoded.username, iat: decoded.iat, exp: decoded.exp };
}

/**
 * AuthError carries an HTTP status code so raw-IncomingMessage paths
 * (e.g. tus hooks) can re-throw with a status the caller maps onto
 * its own response object.
 */
export class AuthError extends Error {
  statusCode: number;
  /** Stable code for the client; the message stays the English log text. */
  code: ErrorCode;
  constructor(message: string, statusCode: number, code: ErrorCode = 'unauthorized') {
    super(message);
    this.statusCode = statusCode;
    this.code = code;
  }
}

/**
 * Resolve an access token to its account: a bot token (`bsb_...`, checked
 * against its stored hash) or a native session JWT. Confirms the account still exists, isn't deleted,
 * and a JWT hasn't been revoked by a password change. Throws AuthError
 * (statusCode = 401) on any failure.
 *
 * Used by Fastify's `authenticate` preHandler AND by raw-IncomingMessage
 * paths (tus hooks) that can't go through the preHandler pipeline.
 */
export async function verifyAccessToken(token: string): Promise<{
  userId: string;
  username: string;
  isBot: boolean;
}> {
  if (isBotTokenString(token)) {
    const resolved = verifyBotToken(token);
    if (resolved === 'deleted') throw new AuthError('This account has been deleted', 401, 'account_deleted');
    if (resolved === 'invalid') throw new AuthError('Invalid or expired token', 401);
    return { ...resolved, isBot: true };
  }
  let payload: JwtPayload;
  try {
    payload = verifyJwt(token);
  } catch {
    throw new AuthError('Invalid or expired token', 401);
  }

  const db = getDb();
  const user = db.select({
    id: schema.users.id,
    isDeleted: schema.users.isDeleted,
    passwordChangedAt: schema.users.passwordChangedAt,
    isBot: schema.users.isBot,
  }).from(schema.users).where(eq(schema.users.id, payload.userId)).get();

  if (!user || user.isDeleted === 1) {
    throw new AuthError('This account has been deleted', 401, 'account_deleted');
  }

  // Reject tokens issued before the last password change (token revocation).
  // NumericDate permits fractional seconds. Do not reopen the same-second
  // revocation window by flooring the existing millisecond cutoff.
  if (user.passwordChangedAt && payload.iat) {
    if (payload.iat < user.passwordChangedAt / 1000) {
      throw new AuthError('Token has been revoked — please log in again', 401);
    }
  }

  if (isRetiredLegacyBotJwt(user)) {
    throw new AuthError('Token has been revoked', 401);
  }

  return {
    userId: payload.userId,
    username: payload.username,
    isBot: user.isBot === 1,
  };
}

/** The token of an `Authorization` header: `Bearer <token>`, or its alias `Bot <token>`. Null for anything else. */
export function tokenFromAuthHeader(header: string | undefined): string | null {
  if (!header) return null;
  for (const scheme of ['Bearer ', 'Bot ']) {
    if (header.startsWith(scheme)) return header.slice(scheme.length);
  }
  return null;
}

export async function authenticate(
  request: FastifyRequest,
  reply: FastifyReply,
): Promise<void> {
  const token = tokenFromAuthHeader(request.headers.authorization);
  if (token === null) {
    reply.code(401).send({ error: 'Missing or invalid authorization header', code: 'unauthorized', statusCode: 401 });
    return;
  }
  try {
    const identity = await verifyAccessToken(token);
    (request as FastifyRequest & { userId: string; username: string }).userId = identity.userId;
    (request as FastifyRequest & { userId: string; username: string }).username = identity.username;
  } catch (err) {
    if (err instanceof AuthError) {
      return reply.code(err.statusCode).send({ error: err.message, code: err.code, statusCode: err.statusCode });
    }
    return reply.code(401).send({ error: 'Invalid or expired token', code: 'unauthorized', statusCode: 401 });
  }
}

export async function requireAdmin(
  request: FastifyRequest,
  reply: FastifyReply,
): Promise<void> {
  const db = getDb();
  const caller = db.select().from(schema.users).where(eq(schema.users.id, request.userId)).get();
  if (!caller || caller.isAdmin !== 1) {
    return reply.code(403).send({ error: 'Only instance admins can perform this action', code: 'forbidden', statusCode: 403 });
  }
}

declare module 'fastify' {
  interface FastifyRequest {
    userId: string;
    username: string;
  }
}
