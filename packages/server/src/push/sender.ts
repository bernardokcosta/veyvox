import { createHash } from 'node:crypto';
import { generateRequestDetails, type RequestDetails } from 'web-push';
import type { PushPayload } from '@veyvox/shared';
import { config } from '../config.js';
import { safePost } from '../utils/ssrf.js';
import { forgetPushEndpoint, holdsPushEndpoint, pushSubscriptionsOf, type PushSubscriptionRow } from './subscriptions.js';
import { getVapidKeys, vapidSubject } from './vapid.js';

/**
 * Sends Web Push (docs/systems/push.md, "Sending"). `web-push` encrypts the
 * payload for the browser and signs the request; `safePost` sends it, because
 * the endpoint is a URL a client supplied.
 *
 * One queue for the whole server bounds the work, however many people a
 * message reaches and however slow a push service is. It lives in memory: a
 * push that is lost with it is a missed notification, never a lost message.
 */

export interface PushDelivery {
  /** How long the push service keeps a message it cannot deliver yet. */
  ttlSeconds: number;
  urgency: 'normal' | 'high';
  /** Keep only the newest undelivered message of a tag. */
  collapse?: boolean;
}

/** Sends one request and returns its status. Tests put their own in. */
export type PushTransport = (endpoint: string, headers: Record<string, string>, body: Buffer) => Promise<number>;

interface Job {
  row: PushSubscriptionRow;
  payload: PushPayload;
  delivery: PushDelivery;
  queuedAt: number;
}

const MAX_IN_FLIGHT = 16;
/** One account's endpoints cannot hold every slot. */
const MAX_IN_FLIGHT_PER_USER = 2;
const MAX_QUEUED = 2_000;
const TIMEOUT_MS = 8_000;
/** Pause after a failed endpoint, doubled for each failure in a row. */
const FIRST_PAUSE_MS = 60_000;
const LONGEST_PAUSE_MS = 60 * 60_000;

const queue: Job[] = [];
const inFlight = new Map<string, number>();
let running = 0;
const paused = new Map<string, { failures: number; until: number }>();

let transport: PushTransport = (endpoint, headers, body) => safePost(endpoint, { headers, body, timeoutMs: TIMEOUT_MS });

/** Replace the transport (tests). Returns a function that puts the previous one back. */
export function setPushTransport(next: PushTransport): () => void {
  const previous = transport;
  transport = next;
  return () => { transport = previous; paused.clear(); };
}

/** The same thing for one browser, and nothing a push service could compare between two people. */
function topicFor(endpoint: string, tag: string): string {
  return createHash('sha256').update(`${endpoint}\n${tag}`).digest('base64url').slice(0, 32);
}

function noteFailure(endpoint: string): void {
  const failures = (paused.get(endpoint)?.failures ?? 0) + 1;
  paused.set(endpoint, { failures, until: Date.now() + Math.min(FIRST_PAUSE_MS * 2 ** (failures - 1), LONGEST_PAUSE_MS) });
}

function forget(endpoint: string): void {
  paused.delete(endpoint);
  forgetPushEndpoint(endpoint);
}

async function deliver({ row, payload, delivery, queuedAt }: Job): Promise<void> {
  const keys = getVapidKeys();
  if (!keys || !holdsPushEndpoint(row.userId, row.endpoint)) return;
  // A ring that waited longer than it lasts has nothing left to say.
  if (Date.now() - queuedAt > delivery.ttlSeconds * 1000) return;

  let request: RequestDetails;
  try {
    request = generateRequestDetails(
      { endpoint: row.endpoint, keys: { p256dh: row.p256dh, auth: row.auth } },
      JSON.stringify(payload),
      {
        vapidDetails: { subject: vapidSubject(), ...keys },
        TTL: delivery.ttlSeconds,
        urgency: delivery.urgency,
        contentEncoding: 'aes128gcm',
        ...(delivery.collapse ? { topic: topicFor(row.endpoint, payload.tag) } : {}),
      },
    );
  } catch {
    // Everything but the browser's own key is ours and valid.
    forget(row.endpoint);
    return;
  }
  const headers: Record<string, string> = {};
  for (const [name, value] of Object.entries(request.headers)) {
    // The transport writes the length of what it sends.
    if (name.toLowerCase() !== 'content-length') headers[name] = String(value);
  }
  let status: number;
  try {
    status = await transport(row.endpoint, headers, request.body ?? Buffer.alloc(0));
  } catch {
    noteFailure(row.endpoint);
    return;
  }
  if (status === 404 || status === 410) forget(row.endpoint);
  else if (status >= 200 && status < 300) paused.delete(row.endpoint);
  else {
    // The status alone: the endpoint is an address.
    console.warn(`[push] A push service answered ${status}`);
    noteFailure(row.endpoint);
  }
}

function pump(): void {
  while (running < MAX_IN_FLIGHT) {
    const next = queue.findIndex((job) => (inFlight.get(job.row.userId) ?? 0) < MAX_IN_FLIGHT_PER_USER);
    if (next === -1) return;
    const [job] = queue.splice(next, 1);
    if (!job) return;
    const { userId } = job.row;
    running += 1;
    inFlight.set(userId, (inFlight.get(userId) ?? 0) + 1);
    void deliver(job)
      .catch((err: unknown) => console.error('[push] Delivery failed:', err instanceof Error ? err.message : 'unknown error'))
      .finally(() => {
        running -= 1;
        const left = (inFlight.get(userId) ?? 1) - 1;
        if (left > 0) inFlight.set(userId, left);
        else inFlight.delete(userId);
        pump();
      });
  }
}

/** Queue `payload` for every browser of these accounts. */
export function pushToUsers(userIds: string[], payload: PushPayload, delivery: PushDelivery): void {
  if (!config.webPushEnabled || userIds.length === 0) return;
  const now = Date.now();
  for (const [endpoint, pause] of paused) {
    // A pause outlives its end, so the next failure waits longer, but not forever.
    if (pause.until + LONGEST_PAUSE_MS < now) paused.delete(endpoint);
  }
  for (const row of pushSubscriptionsOf(userIds)) {
    if ((paused.get(row.endpoint)?.until ?? 0) > now) continue;
    if (queue.length >= MAX_QUEUED) {
      console.warn('[push] Too many pushes are waiting; the rest of this one is dropped');
      break;
    }
    queue.push({ row, payload, delivery, queuedAt: now });
  }
  pump();
}

/** Resolves when nothing is queued or on its way (tests). */
export async function pushIdle(): Promise<void> {
  while (running > 0 || queue.length > 0) await new Promise((resolve) => setTimeout(resolve, 1));
}
