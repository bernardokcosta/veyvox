import { isCurrentPendingBubble, usePendingMessageStore, type PendingBubble } from './pendingMessageStore';
import { useAuthStore } from './authStore';
import { useTransferStore } from './transferStore';
import { useUIStore } from './uiStore';
import { getChannelKind, useSpaceStore } from './spaceStore';
import { api, HttpError, RateLimitError } from '../api/client';
import i18n from '../i18n';

let started = false;
let users = 0;
let generation = 0;
let stopSubscriptions: (() => void) | null = null;

function releaseLifecycle(): () => void {
  let disposed = false;
  return () => {
    if (disposed) return;
    disposed = true;
    if (--users !== 0) return;
    started = false;
    generation++;
    stopSubscriptions?.(); stopSubscriptions = null;
    channelsSettled = false;
  };
}

/**
 * Once the current server's ready arrives, an unlisted channel is gone or
 * inaccessible. Pending content stays available for retry or discard.
 */
let channelsSettled = false;

/** Called after the sole ready snapshot has been applied to channel stores. */
export function notePendingReady(): void {
  channelsSettled = true;
  if (!started) return;
  dispatchReady();
  // A new connection proves the network is back. Only when the server
  // recognises repeats: without that, a refresh `ready` is no reason to risk one.
  if (usePendingMessageStore.getState().idempotentSends) retryFailed();
}

/**
 * Dispatch every bubble that is ready and not dispatched yet. A bubble whose
 * channel the client does not know yet (no ready has listed it) waits: the
 * endpoint depends on what the channel is. It is dispatched
 * by the spaceStore subscription below once a listing or event names it, and
 * fails once the current server's ready omits it.
 */
function dispatchReady(): void {
  if (!started) return;
  for (const b of usePendingMessageStore.getState().listReadyForDeferredSend()) {
    if (sentClientIds.has(dispatchKey(b))) continue;
    if (getChannelKind(b.channelId) === 'unknown') {
      if (channelsSettled) usePendingMessageStore.getState().markFailed(b.clientId);
      continue;
    }
    sentClientIds.add(dispatchKey(b));
    // A text send already failed once before it joined the queue, so it gets
    // one attempt here and not the immediate second one.
    void deferredSend(b, b.transferIds.length === 0 ? 1 : 0);
  }
}

/**
 * Repeat the failed sends that may be repeated without asking
 * (`listFailedRetryable`). Each channel's are sent one after the other, so
 * messages written offline arrive in the order they were written; one that
 * fails again leaves the rest of its channel for the next occasion.
 */
function retryFailed(): void {
  const byChannel = new Map<string, PendingBubble[]>();
  for (const b of usePendingMessageStore.getState().listFailedRetryable(Date.now())) {
    if (sentClientIds.has(dispatchKey(b)) || getChannelKind(b.channelId) === 'unknown') continue;
    // Claim before any mutation: markSending can synchronously notify the
    // ready subscriber, which must not issue a second request for this id.
    sentClientIds.add(dispatchKey(b));
    byChannel.set(b.channelId, [...(byChannel.get(b.channelId) ?? []), b]);
  }
  for (const bubbles of byChannel.values()) void retryInOrder(bubbles, generation);
}

async function retryInOrder(bubbles: PendingBubble[], revision: number): Promise<void> {
  let blocked = false;
  for (const b of bubbles) {
    const queued = usePendingMessageStore.getState().listForChannel(b.channelId).find(row => row.clientId === b.clientId);
    // Discarded, sent again by hand, or its lifecycle ended meanwhile.
    if (blocked || !started || revision !== generation || queued?.state !== 'failed') {
      sentClientIds.delete(dispatchKey(b));
      continue;
    }
    usePendingMessageStore.getState().bumpRetry(b.clientId);
    usePendingMessageStore.getState().markSending(b.clientId);
    // Counts as the one attempt of this occasion: no immediate second one.
    if (await deferredSend(b, 1) === 'unconfirmed') blocked = true;
  }
}

/** Call once at app start. Idempotent against StrictMode/HMR remounts. */
export function startPendingMessageOrchestrator(): () => void {
  users++;
  if (started) return releaseLifecycle();
  started = true;
  const revision = ++generation;
  const alive = () => started && generation === revision;
  const disposers: Array<() => void> = [];
  stopSubscriptions = () => { for (const dispose of disposers) dispose(); };
  disposers.push(useAuthStore.subscribe((state, previous) => {
    if (state.sessionRevision !== previous.sessionRevision) channelsSettled = false;
  }));

  // 1. TTL discard with toast
  const dropped = usePendingMessageStore.getState().discardExpired(Date.now());
  for (const b of dropped) {
    useUIStore.getState().addToast(
      b.transferIds.length === 0
        ? i18n.t('chat:feedback.sendExpired', { content: b.content.length > 100 ? `${b.content.slice(0, 100)}…` : b.content })
        : i18n.t('chat:feedback.uploadExpired', { content: b.content || i18n.t('chat:feedback.attachmentOnly') }),
      'warning',
    );
  }

  // 2. All-transfers-already-complete branch (handles bubbles whose uploads
  //    finished while the tab was closed)
  dispatchReady();

  // 3. Subscribe: any time relevant transfer state changes, re-check ready
  //    bubbles. Dedup by a (id|state|attachmentId) signature so we don't
  //    re-run on every progress tick. `sentClientIds` further dedups
  //    per-bubble dispatch.
  let lastStateSig = '';
  disposers.push(useTransferStore.subscribe((s) => {
    if (!alive()) return;
    const sig = Array.from(s.transfers.values())
      .map((t) => `${t.id}|${t.state}|${t.attachmentId ?? ''}`)
      .sort()
      .join(',');
    if (sig === lastStateSig) return;
    lastStateSig = sig;

    // Mark bubbles as 'failed' when any of their transfers are in a terminal-failure
    // state (aborted or failed). This surfaces the retry/discard row in Message.tsx
    // instead of leaving the bubble stuck in 'sending' forever.
    const allTransfers = useTransferStore.getState().transfers;
    for (const list of usePendingMessageStore.getState().bubbles.values()) {
      for (const b of list) {
        if (b.state !== 'sending' || !isCurrentPendingBubble(b)) continue;
        const anyBad = b.transferIds.some((tid) => {
          const t = allTransfers.get(tid);
          return t && (t.state === 'failed' || t.state === 'aborted');
        });
        if (anyBad) {
          usePendingMessageStore.getState().markFailed(b.clientId);
        }
      }
    }

    dispatchReady();
  }));

  // 3b. Also re-check when pendingMessageStore mutates (e.g., new bubble appended
  //     AFTER boot, with all transfers already completed — eager-upload path).
  //     Without this, a bubble that becomes ready by virtue of pendingMessageStore
  //     changing — not transferStore — is never dispatched.
  let lastBubblesSig = '';
  disposers.push(usePendingMessageStore.subscribe((s) => {
    if (!alive()) return;
    const sig = Array.from(s.bubbles.values())
      .flat()
      .map((b) => `${b.clientId}|${b.state}|${b.retryCount}`)
      .sort()
      .join(',');
    if (sig === lastBubblesSig) return;
    lastBubblesSig = sig;

    dispatchReady();
  }));

  // 3c. Re-check when the client learns channels: a bubble restored at boot
  //     waits for the ready that lists its channel. The index and the DM list
  //     are replaced on every change, so a reference check is enough.
  let lastChannelIndex = useSpaceStore.getState().spaceChannelIndex;
  let lastDmChannels = useSpaceStore.getState().dmChannels;
  disposers.push(useSpaceStore.subscribe((s) => {
    if (!alive()) return;
    if (s.spaceChannelIndex === lastChannelIndex && s.dmChannels === lastDmChannels) return;
    lastChannelIndex = s.spaceChannelIndex;
    lastDmChannels = s.dmChannels;
    dispatchReady();
  }));

  // 4. Auto-retry on `online`: the failure was most likely the network's.
  const onOnline = () => { if (alive()) retryFailed(); };
  window.addEventListener('online', onOnline);
  disposers.push(() => window.removeEventListener('online', onOnline));
  return releaseLifecycle();
}

const sentClientIds = new Set<string>();
const dispatchKey = (b: PendingBubble) => JSON.stringify([b.origin, b.uploaderUserId, b.clientId, b.createdAtLocal]);

/**
 * How a queued send ended: `settled` (delivered, or its message is gone
 * again), `refused` by the server, `unconfirmed` (no answer; it may have been
 * stored), or `stale` when the session or lifecycle it belonged to is over.
 */
type SendOutcome = 'settled' | 'refused' | 'unconfirmed' | 'stale';

async function deferredSend(b: PendingBubble, attempt = 0, revision = generation): Promise<SendOutcome> {
  const session = useAuthStore.getState().sessionRevision;
  const alive = () => started && revision === generation && session === useAuthStore.getState().sessionRevision && isCurrentPendingBubble(b);
  try {
    if (!alive()) return 'stale';
    const transfers = useTransferStore.getState().transfers;
    const attachmentIds = b.transferIds
      .map((tid) => transfers.get(tid)?.attachmentId)
      .filter((id): id is string => Boolean(id));
    const isDm = getChannelKind(b.channelId) === 'dm';

    try {
      if (!alive()) return 'stale';
      const message = { content: b.content, attachments: attachmentIds, replyToId: b.replyToId ?? undefined, clientId: b.clientId };
      if (isDm) await api.dm.sendMessageReceipt(b.channelId, message);
      else await api.channels.sendMessageReceipt(b.channelId, message);
      // An acknowledged request already handed off is delivered,
      // not a queued draft. Settle it even after teardown to avoid duplicate
      // delivery on recovery; teardown itself never discards pending contents.
      usePendingMessageStore.getState().removeByClientId(b.channelId, b.clientId, b);
      return 'settled';
    } catch (err) {
      if (!alive()) return 'stale';
      const status = err instanceof HttpError ? err.status : 0;
      const isRateLimited = err instanceof RateLimitError;

      // An earlier attempt was stored and its message deleted since: the send
      // is over, and repeating it must not bring the message back.
      if (status === 404 && (err as HttpError).code === 'message_not_found') {
        usePendingMessageStore.getState().removeByClientId(b.channelId, b.clientId, b);
        return 'settled';
      }
      if ((status >= 400 && status < 500) || isRateLimited) {
        // A server refusal is not an offline send: retain it for the user's
        // explicit retry, without replaying it on a later browser online event.
        usePendingMessageStore.getState().bumpRetry(b.clientId);
        usePendingMessageStore.getState().markFailed(b.clientId, true);
        return 'refused';
      }
      if (attempt === 0 && navigator.onLine) {
        usePendingMessageStore.getState().bumpRetry(b.clientId);
        return await deferredSend(b, 1, revision);
      }
      usePendingMessageStore.getState().markFailed(b.clientId);
      return 'unconfirmed';
    }
  } finally {
    sentClientIds.delete(dispatchKey(b));
    // A new lifecycle may have waited for this old in-flight request.
    if (started && revision !== generation) dispatchReady();
  }
}
