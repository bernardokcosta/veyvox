/*
 * Veyvox notification worker (docs/systems/push.md, "Service worker").
 *
 * Shows what the server pushes, and routes a click on a notification to the
 * app. It is registered under a scope no page lives in, so it controls nothing
 * and serves no request. It is not part of the app's Workbox worker, which
 * waits for the update prompt before it activates.
 *
 * A push carries data, not sentences (`PushPayload` in @veyvox/shared). The
 * page leaves the words in Cache Storage, in the language chosen there.
 */

const STRINGS_CACHE = 'veyvox-notification-strings';
const STRINGS_URL = '/__push/strings.json';
/** How long a call rings (the server's ring timeout, less the way here). */
const RING_MS = 45_000;

const ENGLISH = {
  attachmentOnly: 'Sent an attachment',
  sticker: 'Sticker',
  callTitle: 'Incoming Call',
  callBody: '{{name}} is calling you',
  missedCallTitle: 'Missed call',
  friendTitle: 'Friend request',
  friendBody: '{{name}} wants to be your friend',
};

self.addEventListener('install', () => { self.skipWaiting(); });

async function strings() {
  try {
    const stored = await (await self.caches.open(STRINGS_CACHE)).match(STRINGS_URL);
    if (stored) return { ...ENGLISH, ...(await stored.json()) };
  } catch {
    // Storage is unavailable: English.
  }
  return ENGLISH;
}

function fill(template, values) {
  return template.replace(/\{\{(\w+)\}\}/g, (_, key) => values[key] ?? '');
}

function describe(push, words) {
  switch (push.kind) {
    case 'message': {
      const { authorName: author, channelName: channel, spaceName: space } = push;
      const title = push.spaceId ? `${author} (#${channel}, ${space})`
        : channel ? `${author} (${channel})` : author;
      return { title, body: push.text || (push.sticker ? words.sticker : words.attachmentOnly) };
    }
    case 'incoming_call':
      return { title: words.callTitle, body: fill(words.callBody, { name: push.callerName }) };
    case 'missed_call':
      return { title: words.missedCallTitle, body: push.callerName };
    case 'friend_request':
      return { title: words.friendTitle, body: fill(words.friendBody, { name: push.fromName }) };
    default:
      return null;
  }
}

/** Whether the open app already showed this, or something newer in the same place. */
function isShown(push, shown) {
  return shown.some(({ data }) => {
    if (!data || data.kind !== push.kind) return false;
    // Ids are decimal snowflakes.
    return push.kind !== 'message' || (!!data.id && BigInt(data.id) >= BigInt(push.id));
  });
}

function appWindows() {
  return self.clients.matchAll({ type: 'window', includeUncontrolled: true });
}

async function closeRing(tag) {
  await new Promise((resolve) => { self.setTimeout(resolve, RING_MS); });
  for (const ring of await self.registration.getNotifications({ tag })) {
    if (ring.data?.kind === 'incoming_call') ring.close();
  }
}

self.addEventListener('push', (event) => {
  let push = null;
  try {
    push = event.data?.json();
  } catch {
    return;
  }
  if (push?.v !== 1 || typeof push.tag !== 'string') return;
  event.waitUntil((async () => {
    // The user is looking at the app, which has its own cues.
    if ((await appWindows()).some((client) => client.focused)) return;
    const text = describe(push, await strings());
    if (!text || isShown(push, await self.registration.getNotifications({ tag: push.tag }))) return;
    await self.registration.showNotification(text.title, {
      body: text.body,
      tag: push.tag,
      renotify: push.kind !== 'missed_call',
      silent: push.kind === 'missed_call',
      icon: '/icons/icon-192.png',
      requireInteraction: push.kind === 'incoming_call',
      data: { kind: push.kind, id: push.id, channelId: push.channelId, spaceId: push.spaceId ?? undefined },
    });
    if (push.kind === 'incoming_call') await closeRing(push.tag);
  })());
});

self.addEventListener('notificationclick', (event) => {
  const { data } = event.notification;
  event.notification.close();
  event.waitUntil((async () => {
    const windows = await appWindows();
    const target = windows.find((client) => client.visibilityState === 'visible') ?? windows[0];
    if (target) {
      target.postMessage({ type: 'veyvox-notification-click', data });
      await target.focus().catch(() => undefined);
      return;
    }
    const place = data?.channelId ? `${encodeURIComponent(data.spaceId ?? '@me')}/${encodeURIComponent(data.channelId)}` : '@me';
    // The mark lets a phone open the conversation itself, not its list.
    await self.clients.openWindow(`/channels/${place}#notification`);
  })());
});
