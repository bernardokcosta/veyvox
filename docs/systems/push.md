# Web Push

Notifications that arrive while Veyvox is closed, in browsers, installed web apps and the
[Android app](mobile-native.md). The app for computers does not use it: it stays in the tray.

## What leaves the server

A push goes to the service of the browser's maker, or on Android to that of the app which the
person chose for it ([UnifiedPush](https://unifiedpush.org/)). It sees:

- the subscription's address, the time, the size and the server's IP address;
- the lifetime, urgency and a topic (a hash of the address and tag, so it names nothing);
- the server's signature, whose contact is the public origin (or `mailto:push@<host>` without
  https).

The content (names, text, ids) is encrypted for that browser (RFC 8291, `aes128gcm`), and each
request is signed with the server's key (VAPID, RFC 8292). Logs hold status codes only, never
addresses, names or text.

`WEB_PUSH_ENABLED=false` turns it off: no key is given, registering is `push_disabled`, stored
subscriptions are deleted at start and nothing is sent.

## Subscriptions

| Route (signed in) | |
|-------------------|---|
| `GET /api/push/config` | `{publicKey}`, null when off |
| `PUT /api/push/subscriptions` | `{endpoint, keys: {p256dh, auth}}` -> 204 |
| `DELETE /api/push/subscriptions` | `{endpoint}` -> 204, your own only |

- The address must be https, at most 2048, and resolve to a public address (checked again at every
  send; redirects are not followed). Bad input is `validation_failed` with `details.field`.
- Bots and tokens that never expire cannot register (`forbidden`). 20 at once, then 1 per 3 s.
- A subscription belongs to one account and ends with the session that made it. 10 per account,
  the latest kept. The same address registered by another account moves to it.
- It is dropped on unsubscribe, session expiry, password change or reset, account deletion, when
  the push service answers 404 or 410, or when its keys or address are no longer usable.
- The server's key pair is made at first need and never changes, or every browser would have to
  subscribe again. The private key is in no response.

## Who is notified

| Event | Who | Lifetime, urgency |
|-------|-----|-------------------|
| Message in a space | members who may see and read the channel, by their settings | 1 day, normal |
| Direct or group message | the other members | 1 day, high |
| Incoming call | the other members | 45 s, high |
| Missed call | those who did not answer or decline | 1 day, normal |
| Friend request | the person asked | 7 days, normal |

- Never the author, never someone on Do Not Disturb, never for system messages.
- Space messages follow mute and the notification level (channel, else space, else mentions),
  including suppression of @everyone and role mentions. Only mentions the message was allowed to
  make count. Conversations have no mute.
- Messages of bots and webhooks count.
- The same rule decides alerts in open clients (`crates/client/src/world/alerts.rs`,
  [sounds.md](sounds.md)). That of the server is in `crates/services/src/push/alerts.rs`; change both
  together.

## Payload

JSON, made in `crates/services/src/push/`, always `v: 1`, with a `kind` and `tag`:

| kind | tag | fields |
|------|-----|--------|
| `message` | `msg:<channelId>` | `id, channelId, spaceId, authorName, channelName, spaceName, text, sticker` |
| `incoming_call`, `missed_call` | `call:<id>` | `channelId, callerName` |
| `friend_request` | `friend:<fromId>` | `fromName` |

`channelName` is null in a 1-on-1. `text` is at most 200 characters with Markdown marks removed and
mentions shown as names; it is null for a sticker. Names are at most 80. The whole fits 4096 bytes
encrypted.

## Sending

Best effort, from memory: nothing is retried after a restart. Up to 1000 events and 2000 sends
wait (more are dropped with a warning); 16 send at once, 2 per account, 8 s timeout. A push older
than its lifetime is skipped, and ownership is checked again before each send. A failing address is
paused for 1 minute, doubling to 1 hour.

## Service worker

`crates/web/page/push-sw.js`, separate from the worker that keeps the page
([web-security.md](web-security.md#how-the-page-is-delivered)), registered with a scope (`/__push/`) that
controls no page. It must:

- ignore a payload whose `v` is not 1;
- show nothing while a window of the app is focused, or when the same thing is already shown (for
  messages, an id not newer than the one shown under that tag);
- alert again when a tag is replaced, except for a missed call, which is silent; keep a ringing
  call on screen and close it after 45 s;
- take its wording from what the page stored in the language chosen there (Cache Storage,
  `veyvox-notification-strings`; English if none), since it has no texts of its own;
- on click, focus an open window and tell it what was clicked, else open the conversation.

## On Android

There is no browser that wakes the app. The person installs an app for UnifiedPush and chooses it, or the
system has one, and it hands over what comes (`crates/android/src/push/`, `PushReceiver.java`).

- The keys are made on the phone, so that app sees only encrypted bytes. What does not carry the token
  that was given to it is ignored.
- A push waits a moment, so that an app that still runs shows it first, and nothing is shown twice.
- Nothing is shown while Veyvox is on the screen.

## Client rules

- In a browser only the switch in the settings asks for the permission. The Android app asks once, after
  somebody signed in and never during a call.
- A browser needs a secure context, and an iPhone also that Veyvox is on its home screen. The settings say
  which of these is missing. Not offered in the app for computers.
- Register again with every new session, and when the window comes to the front after it failed.
  Subscribe again if the server's key differs.
- On sign-out, tell the server first, then unsubscribe.
- Notifications of an open page go through the same worker with the same `kind` and `tag`, so one
  thing is shown once. Those of a conversation are closed when it is read, those of a call when it stops
  ringing.

The server does not know which device is being looked at, so another device may still notify.

## Where it is

| Path | What |
|------|------|
| `crates/services/src/push/` | subscriptions, who is notified, encryption, the outbox |
| `crates/server/src/http/push.rs` | routes |
| `crates/ui/src/push.rs` | when a client registers and when it stops |
| `crates/ui/src/alerts/` | what an open client tells, and what it takes away again |
| `crates/android/src/push/` | the Android side: asking to be told, and opening what comes |
| `crates/web/page/push-sw.js` | the worker of browsers |
| `crates/web/src/browser/notices.rs`, `workers.rs` | the browser side |
