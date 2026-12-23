import type { FastifyInstance } from 'fastify';
import type { PushConfigResponse } from '@veyvox/shared';
import { config } from '../config.js';
import { deletePushSubscription, parsePushSubscription, savePushSubscription } from '../push/subscriptions.js';
import { getOrCreateVapidKeys } from '../push/vapid.js';
import { authenticate, tokenFromAuthHeader, verifyJwt } from '../utils/auth.js';
import { isBotTokenString } from '../utils/botTokens.js';
import { sendError } from '../utils/httpErrors.js';
import { validateExternalUrl } from '../utils/ssrf.js';

/** Web Push registration (docs/systems/push.md, api.md "Web Push"). */
export async function pushRoutes(app: FastifyInstance): Promise<void> {
  // GET /api/push/config - The key a browser subscribes with
  app.get('/api/push/config', { preHandler: authenticate }, async (_request, reply) => {
    const body: PushConfigResponse = { publicKey: config.webPushEnabled ? getOrCreateVapidKeys().publicKey : null };
    return reply.code(200).send(body);
  });

  // PUT /api/push/subscriptions - Push to this browser until this session ends
  app.put('/api/push/subscriptions', {
    preHandler: authenticate,
    config: { rateLimit: { max: 20, timeWindow: '1 minute' } },
  }, async (request, reply) => {
    if (!config.webPushEnabled) return sendError(reply, 403, 'push_disabled');
    const token = tokenFromAuthHeader(request.headers.authorization) ?? '';
    // A subscription belongs to a person's browser, and a bot token has no end.
    if (isBotTokenString(token)) return sendError(reply, 403, 'forbidden');
    const parsed = parsePushSubscription(request.body);
    if (!parsed.ok) return sendError(reply, 400, 'validation_failed', { field: parsed.field });
    try {
      // The server will send requests to this URL; safePost checks it again each time.
      await validateExternalUrl(parsed.subscription.endpoint);
    } catch {
      return sendError(reply, 400, 'validation_failed', { field: 'endpoint' });
    }
    const { exp = 0 } = verifyJwt(token);
    savePushSubscription(request.userId, parsed.subscription, exp * 1000);
    return reply.code(204).send();
  });

  // DELETE /api/push/subscriptions - Sign-out, or notifications turned off in this browser
  app.delete<{ Body: { endpoint?: unknown } | undefined }>('/api/push/subscriptions', { preHandler: authenticate }, async (request, reply) => {
    const endpoint = request.body?.endpoint;
    if (typeof endpoint !== 'string') return sendError(reply, 400, 'validation_failed', { field: 'endpoint' });
    deletePushSubscription(request.userId, endpoint);
    return reply.code(204).send();
  });
}
