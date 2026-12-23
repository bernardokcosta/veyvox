import { and, eq, isNull } from 'drizzle-orm';
import { generateVAPIDKeys } from 'web-push';
import { getDb, schema } from '../db/index.js';
import { getPublicOrigin } from '../utils/publicOrigin.js';

/**
 * The key pair this server signs Web Push with (RFC 8292). Made when the first
 * browser asks for it and then kept: every subscription is bound to the public
 * key it was made with. The private key stays in `instance_settings`, next to
 * the GIF key, and only the sender reads it.
 */
export interface VapidKeys {
  publicKey: string;
  privateKey: string;
}

/** The pair, or null while no browser ever asked for one. */
export function getVapidKeys(): VapidKeys | null {
  const t = schema.instanceSettings;
  const row = getDb().select({ publicKey: t.pushVapidPublicKey, privateKey: t.pushVapidPrivateKey })
    .from(t).where(eq(t.id, 1)).get();
  return row?.publicKey && row.privateKey ? { publicKey: row.publicKey, privateKey: row.privateKey } : null;
}

export function getOrCreateVapidKeys(): VapidKeys {
  const existing = getVapidKeys();
  if (existing) return existing;
  const t = schema.instanceSettings;
  const { publicKey, privateKey } = generateVAPIDKeys();
  getDb().update(t).set({ pushVapidPublicKey: publicKey, pushVapidPrivateKey: privateKey })
    .where(and(eq(t.id, 1), isNull(t.pushVapidPrivateKey))).run();
  const stored = getVapidKeys();
  if (!stored) throw new Error('The push key could not be stored');
  return stored;
}

/** How a push service reaches the operator: https, or mailto for a server without it (development). */
export function vapidSubject(): string {
  const url = new URL(getPublicOrigin());
  return url.protocol === 'https:' ? url.origin : `mailto:push@${url.hostname}`;
}
