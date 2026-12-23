import { and, asc, eq, gt, inArray, lte } from 'drizzle-orm';
import type { PushSubscriptionRequest } from '@veyvox/shared';
import { getDb, schema } from '../db/index.js';
import { batchInArray } from '../utils/sqlBatch.js';

/**
 * Web Push subscriptions (docs/systems/push.md, "Subscriptions"). A row is a
 * browser's push endpoint bound to the account that registered it, until the
 * session it registered with ends.
 */

/** Browsers one account keeps; past it the one registered longest ago goes. */
export const MAX_PUSH_SUBSCRIPTIONS_PER_USER = 10;

/** Longest endpoint URL accepted. The push services in use stay well under 1 KiB. */
export const MAX_PUSH_ENDPOINT_LENGTH = 2048;

export type PushSubscriptionRow = typeof schema.pushSubscriptions.$inferSelect;

/** Decoded length of an unpadded base64url string, or -1 when it is not one. */
function base64UrlByteLength(value: unknown): number {
  if (typeof value !== 'string' || !/^[A-Za-z0-9_-]+$/.test(value)) return -1;
  return Buffer.from(value, 'base64url').length;
}

/**
 * The subscription a request carries, or the field that is wrong. The endpoint
 * must be an https URL without credentials, and the keys have the sizes RFC
 * 8291 fixes: a 65-byte P-256 point and a 16-byte secret. Whether the host is
 * a public address needs DNS and is checked by the route.
 */
export function parsePushSubscription(body: unknown):
  | { ok: true; subscription: PushSubscriptionRequest }
  | { ok: false; field: string } {
  if (typeof body !== 'object' || body === null) return { ok: false, field: 'body' };
  const { endpoint, keys } = body as { endpoint?: unknown; keys?: unknown };
  if (typeof endpoint !== 'string' || endpoint.length > MAX_PUSH_ENDPOINT_LENGTH || !URL.canParse(endpoint)) {
    return { ok: false, field: 'endpoint' };
  }
  const url = new URL(endpoint);
  if (url.protocol !== 'https:' || url.username || url.password) return { ok: false, field: 'endpoint' };
  if (typeof keys !== 'object' || keys === null) return { ok: false, field: 'keys' };
  const { p256dh, auth } = keys as { p256dh?: unknown; auth?: unknown };
  if (base64UrlByteLength(p256dh) !== 65) return { ok: false, field: 'keys.p256dh' };
  if (base64UrlByteLength(auth) !== 16) return { ok: false, field: 'keys.auth' };
  return { ok: true, subscription: { endpoint, keys: { p256dh: p256dh as string, auth: auth as string } } };
}

/**
 * Bind an endpoint to `userId` until `expiresAt`, whoever had it before, and
 * drop what is over the account's limit.
 */
export function savePushSubscription(userId: string, { endpoint, keys }: PushSubscriptionRequest, expiresAt: number): void {
  const now = Date.now();
  const t = schema.pushSubscriptions;
  getDb().transaction((tx) => {
    tx.delete(t).where(lte(t.expiresAt, now)).run();
    const bound = { userId, p256dh: keys.p256dh, auth: keys.auth, registeredAt: now, expiresAt };
    tx.insert(t).values({ endpoint, createdAt: now, ...bound })
      .onConflictDoUpdate({ target: t.endpoint, set: bound }).run();
    const endpoints = tx.select({ endpoint: t.endpoint }).from(t)
      .where(eq(t.userId, userId)).orderBy(asc(t.registeredAt), asc(t.createdAt)).all()
      .map((row) => row.endpoint).filter((stored) => stored !== endpoint);
    const excess = endpoints.slice(0, Math.max(0, endpoints.length + 1 - MAX_PUSH_SUBSCRIPTIONS_PER_USER));
    if (excess.length > 0) tx.delete(t).where(inArray(t.endpoint, excess)).run();
  });
}

/** Remove an endpoint, only when `userId` holds it. */
export function deletePushSubscription(userId: string, endpoint: string): void {
  const t = schema.pushSubscriptions;
  getDb().delete(t).where(and(eq(t.endpoint, endpoint), eq(t.userId, userId))).run();
}

/** Every session of the account ended: a new password. */
export function deletePushSubscriptionsOf(userId: string): void {
  getDb().delete(schema.pushSubscriptions).where(eq(schema.pushSubscriptions.userId, userId)).run();
}

/** Remove what the push service reported gone. */
export function forgetPushEndpoint(endpoint: string): void {
  getDb().delete(schema.pushSubscriptions).where(eq(schema.pushSubscriptions.endpoint, endpoint)).run();
}

/** At boot with push turned off: no endpoint stays behind. */
export function deleteAllPushSubscriptions(): void {
  getDb().delete(schema.pushSubscriptions).run();
}

/** The live subscriptions of these accounts. */
export function pushSubscriptionsOf(userIds: string[]): PushSubscriptionRow[] {
  const t = schema.pushSubscriptions;
  return batchInArray(userIds, (chunk) => getDb().select().from(t)
    .where(and(inArray(t.userId, chunk), gt(t.expiresAt, Date.now()))).all());
}

/** Whether a queued push may still go to this endpoint: it may have moved or gone meanwhile. */
export function holdsPushEndpoint(userId: string, endpoint: string): boolean {
  const t = schema.pushSubscriptions;
  return getDb().select({ userId: t.userId }).from(t).where(eq(t.endpoint, endpoint)).get()?.userId === userId;
}

/** Those of `userIds` with a live subscription. */
export function pushUsersAmong(userIds: string[]): string[] {
  const t = schema.pushSubscriptions;
  const rows = batchInArray(userIds, (chunk) => getDb().selectDistinct({ userId: t.userId }).from(t)
    .where(and(inArray(t.userId, chunk), gt(t.expiresAt, Date.now()))).all());
  return rows.map((row) => row.userId);
}

/** The members of a space with a live subscription, read from the subscriptions so a large space costs nothing. */
export function pushUsersInSpace(spaceId: string): string[] {
  const t = schema.pushSubscriptions, m = schema.spaceMembers;
  return getDb().selectDistinct({ userId: t.userId }).from(t)
    .innerJoin(m, and(eq(m.userId, t.userId), eq(m.spaceId, spaceId)))
    .where(gt(t.expiresAt, Date.now())).all().map((row) => row.userId);
}
