# Web Push

A browser that turned notifications on is told of messages, calls and friend
requests while Veyvox is closed there. The desktop app and the Android app have
notifications of their own and take no part in this (desktop.md, mobile-native.md).

- Server: `packages/server/src/push/`, `routes/push.ts`
- Worker: `packages/web/public/push-sw.js`
- Client: `platform/webPush.ts`, `components/WebPushController.tsx`,
  `stores/deviceNotificationStore.ts`, `modals/settingsPanels/NotificationsPanel.tsx`
- The rule for what alerts: `packages/shared/src/messageAlerts.ts` (sounds.md,
  "Which messages alert"), the same one the open client uses

## What leaves the server

Nothing, until someone turns notifications on in a browser. From then on the
server sends requests to the push service of that browser's maker (Google,
Mozilla, Apple, Microsoft), which every browser requires for this. That service
sees:

- the endpoint, an address it made itself for this browser;
- when a push is sent, its size, its urgency and how long to keep it;
- the server's IP address, and its public origin in the signature (VAPID, RFC 8292);
- for messages and calls a topic, which replaces an undelivered push of the same
  conversation. It is a hash that includes the endpoint, so it cannot be compared
  between two people.

It does not see what a notification says. The payload is encrypted for the browser
(RFC 8291) with keys the push service never gets: names, channel and space, and at
most 200 characters of the message, which is what the notification shows. Endpoints,
names and texts are never logged; a refused push logs its HTTP status.

**Turning it off.** `WEB_PUSH_ENABLED=false` stops all of it. No key is handed
out, a registration is refused with `403 push_disabled`, and the stored
subscriptions are deleted at the next start. Browsers still show notifications while
Veyvox is open, and the settings page says so. Nothing needs to be set up to use
push: the server makes its signing key when the first browser asks for it. The
private key stays in `instance_settings` and is in no response.

## Subscriptions

`PUT /api/push/subscriptions` binds an endpoint to the account and to the session
that sent it (api.md, "Web Push"). The endpoint is a URL a client chose, so it must
be https on a public address, checked when it is registered and again on each send
(`safePost` in `utils/ssrf.ts`: pinned address, no redirect).

An account keeps the 10 browsers registered last. A row ends when:

- the browser signs out or turns notifications off;
- the session's token expires (`expires_at`, checked on every send);
- the password changes or an admin resets it: all rows of the account go, and the
  browser that changed it registers again with its new token;
- the account is deleted;
- the push service answers 404 or 410;
- another account registers the same browser: the row moves to it.

Bots cannot register.

## What is pushed

| Kind | To whom | Kept by the push service |
|------|---------|--------------------------|
| Space message | members it alerts by their settings (level, mute, suppressed mentions) who can view the channel and read its history | 1 day |
| Direct message | the other members | 1 day |
| Incoming call | the other members | 45 seconds |
| Missed call | those who did not decline; replaces the ring | 1 day |
| Friend request | its receiver | 7 days |

Nobody is pushed their own messages, anything on Do Not Disturb, or a system line
(pokes, pin notices, group changes). Messages of bots and webhooks count like those of
members. The triggers (`push/triggers.ts`) run after the event was stored and sent,
and start from the subscriptions, so a space where nobody has push costs one query.

## Sending

`push/sender.ts` holds one queue in memory for the whole server: 16 requests at a
time, 2 per account, 8 seconds each, 2000 waiting. Past that a push is dropped. An
endpoint that fails is left alone for a minute, doubling up to an hour. A push lost
in a restart is a missed notification, never a lost message. Before each send the row
is read again, so a sign-out also stops what was already queued.

## The worker

`push-sw.js` is registered under the scope `/__push/`, where no page lives. It
controls nothing and serves no request, and is separate from the app's Workbox
worker: that one waits for the update prompt, keeps its precache and is not touched.

A push carries data, and the page leaves the worker its words in Cache Storage in the
language chosen there (English before that). A ring is removed after 45 seconds. A
click focuses an open window and tells it where to go, or opens
`/channels/<space or @me>/<channel>#notification`; the mark makes a phone open the
conversation instead of the list.

### Twice the same

Whether the page or the push comes first is a matter of milliseconds. Both show their
notification through this worker, with the same `tag` per conversation and the
message's id. The worker skips a push when a Veyvox window in this browser has the
focus, or when the tag already shows this message or a newer one.

## Client

`deviceNotificationStore` holds the choice for this device, not for the account. A
browser starts with notifications off, and the permission is asked for only by the
switch in **Settings > Notifications**. The desktop app starts with them on. On
Android the app's own page decides. The panel says which of these applies: not
supported, needs https, needs the Home Screen (iPhone and iPad), blocked in the
browser, off, on and pushed, or on only while Veyvox is open.

`WebPushController` keeps the browser subscribed while they are on, and registers
again after a new session. Signing out tells the server first, while the token still
works, then drops the browser's subscription: a server that missed the request learns
from the push service (410).

Notifications of a conversation close when it is read here or elsewhere
(`hooks/useAlertCleanup.ts`, shared with Android).

## Known limits

- Safari may withdraw a subscription whose pushes show nothing, which happens when a
  window has the focus. The client subscribes again at its next start.
- The server does not know which device you are looking at: with Veyvox open on the
  computer, the phone still gets the push. Reading the conversation does not remove
  it there until Veyvox opens.
- Custom emoji and shortcodes stay as `:name:` in a pushed text.
