# HTTP API

Every route of the server, and what all of them have in common. What a route takes, answers and
refuses is in the document named above its table. Events are in [websocket.md](websocket.md).

Paths are below `/api`, except `/ws`. Every other path outside `/api` answers the page for browsers.

## Conventions

- Bodies are JSON (`Content-Type: application/json`), up to 1 MiB. Uploads and pictures have limits
  of their own ([uploads.md](uploads.md)). Fields the server does not know are ignored.
- **Ids are strings** of digits. They are 64-bit numbers, which JavaScript cannot hold. A greater id is
  newer. Sticker packs have UUIDs, and stickers and game icons are named by the hash of the picture.
- **Times** are milliseconds since 1970.
- Lengths of text are counted in UTF-16 units, as JavaScript counts them.
- In a `PATCH`, a field that is left out stays, and `null` clears it where that makes sense.
- `201` means that something was made. Repeating a request that finds it made already answers `200`.
  What has nothing to say answers `{"success": true}`.
- The shapes are in `crates/protocol/src/`, which the server and all clients use.

### Signing in

`Authorization: Bearer <session>`, or `Authorization: Bot <token>` for a bot. Both words work for
both. Every route needs it unless its table says **public**; without it the answer is
`401 unauthorized`. There are no cookies, so no route can be used by another web page on somebody's
behalf ([web-security.md](web-security.md)).

### Refusals

```json
{ "error": "Choose at least 8 characters.", "statusCode": 400, "code": "password_too_short",
  "details": { "min": 8 } }
```

| Field | Meaning |
|---|---|
| `code` | why, for programs. The list is `crates/protocol/src/error_codes.rs`; a code never changes its meaning |
| `statusCode` | the HTTP status. It follows from the code |
| `error` | the same in English, for logs. Clients show their own text for the code |
| `details` | values that belong to it, such as the limit that was passed |
| `retryAfter` | seconds until it is worth trying again. Also in the header `Retry-After` |
| `rateLimitScope` | what there was too much of, see [Limits](#limits) |

- A body that cannot be read or has a wrong type is `validation_failed`.
- An id in the path that is no number is answered like one that does not exist.
- A permission that is missing is `missing_permission` with `details.permission`.
- `internal_error` says nothing about the cause. It is in the log of the server.
- Events over the WebSocket are refused with the same codes.

### Limits

Each limit allows a number of requests at once and gives them back steadily. Going over is
`429 rate_limited`.

| Scope | Who | Limit |
|---|---|---|
| `transport` | an address | each minute: 5,000 API requests, 12,000 files, 6,000 upload requests, 300 connections to `/ws`, 120 to `/health` |
| `http` | an account | each minute: 1,200 reads (`GET`, `HEAD`) and 600 of the rest |
| `http` | an address on public routes | 600 each minute |
| `action` | an account | see below |

| Action | At once | Then |
|---|---|---|
| Send messages, in channels and conversations together | 12 | 2 a second |
| React | 20 | 5 a second |
| Pin | 10 | one per 2 s |
| Search messages | 60 | 2 a second |
| Find people; send space invites | 30 | 30 a minute |
| Ask to join spaces; poke | 5 | one per 12 s |
| Check a password | 10 | one per 12 s |
| Sign in, from one address | 120 | 1 a second |
| Sign in, with one name from one address | 10 | one per 12 s |
| Sign up, from one address | 10 | one per 12 s |
| Check a name or registration invite, from one address | 30 | 30 a minute |
| Preview links; search GIFs | 30 | 30 a minute |

Uploads, stickers, sounds, bots, commands, webhooks, push and reports have limits in their documents.
WebSocket events have [their own](websocket.md#limits).

- A message sent over HTTP and one sent over the WebSocket count together. Repeating something that is
  done already does not count.
- Addresses are generous because many people can share one. An IPv6 address counts as its `/64`. Which
  address a request has behind a proxy is in [web-security.md](web-security.md).
- `DISABLE_RATE_LIMITS=true` turns off the limits by address and account, not those of actions. It is
  for tests.

## Messages

| Path | Methods | What |
|---|---|---|
| `/channels/:id/messages` | GET POST | history (`VIEW_CHANNEL`, `READ_MESSAGE_HISTORY`); send (`SEND_MESSAGES`, files `ATTACH_FILES`) |
| `/messages/:id` | PATCH DELETE | the author; deleting also `MANAGE_MESSAGES` |
| `/messages/:id/reactions/:emoji` | PUT DELETE | `{success, changed}`; adding needs `ADD_REACTIONS` in a channel |
| `/channels/:id/messages/around` | GET | history around one message ([search.md](search.md)) |
| `/channels/:id/search` | GET | search ([search.md](search.md)) |
| `/channels/:id/pins` | GET POST | pins ([dm-system.md](dm-system.md#pins)) |
| `/channels/:id/pins/ack` | POST | how far one saw them |
| `/channels/:id/pins/:messageId` | DELETE | unpin |

Conversations have the same under `/dm`, see [below](#direct-messages).

**Sending.** `{content?, attachments?, replyToId?, clientId?}`, answered with the message. Text is
trimmed, up to 4,000 characters (`content_too_long`); without any there has to be a file
(`message_empty`, in a conversation `content_required`). `attachments` are ids of own uploads
(`attachment_invalid`, `attachment_not_owned`). For `replyToId` and mentions see
[permissions.md](permissions.md#answering-a-message).

**Sending again.** A client that does not know whether its request arrived can repeat it with the same
`clientId`, 8-64 characters of `A-Z a-z 0-9 _ -`. The names belong to the account and are remembered
for 7 days.

| Request | Answer |
|---|---|
| new `clientId`, or none | `201` with the message |
| the same one again | `200` with the message as it is now; nothing else happens |
| the same, and the message was deleted | `404 message_not_found`; it is not sent again |
| the same in another conversation, or malformed | `400 validation_failed` |

**History.** A list of messages, oldest first.

| Query | Page |
|---|---|
| nothing | the newest |
| `before=<id>` | the last ones before it |
| `after=<id>` | the first ones after it |

- `limit` is 50, at most 100. Both cursors are `paging_cursor_conflict`. The message of a cursor need
  not exist any more.
- Fewer messages than `limit` means that this end is reached.

**Editing.** `{content}`. Only text changes, and system messages do not (`message_edit_not_author`,
`system_message_immutable`). **Reactions** are one emoji or one
sticker token, URL-encoded in the path.

## Accounts

[auth.md](auth.md), [social.md](social.md)

| Path | Methods | What |
|---|---|---|
| `/auth/register` | POST | **public.** Sign up |
| `/auth/login` | POST | **public.** Sign in |
| `/auth/check-username` | GET | **public.** Whether a name can be used |
| `/auth/check-invite` | GET | **public.** Whether a registration invite works |
| `/users/@me` | GET PATCH DELETE | own account |
| `/users/@me/verify-password` | POST | check it |
| `/users/@me/change-password` | POST | change it |
| `/users/@me/terms` | PUT | accept the terms |
| `/users/:id` | GET | somebody else |
| `/users/:id/mutuals` | GET | shared friends and spaces |
| `/social/friends` | GET | friends |
| `/social/friends/:id` | DELETE | end a friendship |
| `/social/requests` | GET POST | friend requests |
| `/social/requests/:id` | PATCH DELETE | accept or decline; cancel |
| `/social/discover` | GET | browse people |
| `/social/search` | GET | find people |

## Spaces

[spaces.md](spaces.md), [permissions.md](permissions.md)

| Path | Methods | What |
|---|---|---|
| `/spaces` | GET POST | own spaces; create |
| `/spaces/:id` | GET PATCH DELETE | open; change (`MANAGE_SPACE`); delete (owner) |
| `/spaces/:id/transfer-ownership` | PATCH | owner |
| `/spaces/:id/invite` | POST | the invite code (`CREATE_INVITE`) |
| `/spaces/invite/:code/preview` | GET | **public.** What an invite leads to |
| `/spaces/join` | POST | join by code |
| `/spaces/:id/join` | POST | the same, naming the space |
| `/spaces/:id/request-join` | POST | ask to join |
| `/spaces/:id/join-requests` | GET | `MANAGE_SPACE` |
| `/spaces/:id/join-requests/:requestId` | PATCH | accept or decline (`MANAGE_SPACE`) |
| `/users/@me/join-requests` | GET | own requests |
| `/spaces/:id/members` | GET | members |
| `/spaces/:id/members/:userId` | PATCH DELETE | roles and nickname; leave or kick |
| `/spaces/:id/members/:userId/roles` | POST | give a role (`MANAGE_ROLES`) |
| `/spaces/:id/members/:userId/roles/:roleId` | DELETE | take a role (`MANAGE_ROLES`) |
| `/spaces/:id/bans` | GET POST | `BAN_MEMBERS` |
| `/spaces/:id/bans/:userId` | DELETE | `BAN_MEMBERS` |
| `/spaces/:id/roles` | POST | `MANAGE_ROLES` |
| `/spaces/:id/roles/:roleId` | PATCH DELETE | `MANAGE_ROLES` |
| `/spaces/:id/channels` | GET POST | channels one sees; create (`MANAGE_CHANNELS`) |
| `/spaces/:id/channel-layout` | PATCH | order of channels and categories (`MANAGE_CHANNELS`) |
| `/spaces/:id/categories` | POST | `MANAGE_CHANNELS` |
| `/categories/:id` | PATCH DELETE | `MANAGE_CHANNELS` |
| `/categories/:id/overrides` | GET PUT | `MANAGE_ROLES` |
| `/categories/:id/overrides/:targetType/:targetId` | DELETE | `MANAGE_ROLES` |
| `/channels/:id` | PATCH DELETE | `MANAGE_CHANNELS` in the channel |
| `/channels/:id/viewers` | GET | who sees it (`VIEW_CHANNEL`) |
| `/channels/:id/overrides` | GET PUT | `MANAGE_ROLES` |
| `/channels/:id/overrides/:targetType/:targetId` | DELETE | `MANAGE_ROLES` |
| `/channels/:id/overrides/sync` | POST | follow the category again (`MANAGE_ROLES`) |
| `/users/@me/space-layout` | PUT | order and folders of one's sidebar |
| `/users/@me/notification-settings` | GET | what one is told about |
| `/spaces/:id/notification-settings` | PATCH | the same for a space |
| `/channels/:id/notification-settings` | PATCH | the same for a channel |

## Direct messages

[dm-system.md](dm-system.md). Only members of a conversation can use it.

| Path | Methods | What |
|---|---|---|
| `/dm` | GET POST | open conversations; open one with somebody |
| `/dm/group` | POST | create a group |
| `/dm/space-invite` | POST | send a friend an invite to a space |
| `/dm/:id` | PATCH DELETE | name and picture of a group (owner); hide |
| `/dm/:id/members` | POST DELETE | add somebody; leave |
| `/dm/:id/members/:userId` | DELETE | remove somebody (owner) |
| `/dm/:id/transfer` | POST | hand over a group (owner) |
| `/dm/:id/messages` | GET POST | history; send |
| `/dm/messages/:id` | PATCH DELETE | the author |
| `/dm/:id/messages/around` | GET | history around one message |
| `/dm/:id/search` | GET | search |
| `/dm/:id/pins` | GET POST | pins |
| `/dm/:id/pins/ack` | POST | how far one saw them |
| `/dm/:id/pins/:messageId` | DELETE | unpin |
| `/users/@me/sidebar-dms` | PUT | conversations kept in the sidebar |

## Bookmarks and push

[search.md](search.md#bookmarks), [push.md](push.md)

| Path | Methods | What |
|---|---|---|
| `/bookmarks` | GET | own bookmarks |
| `/bookmarks/keys` | GET | which messages of a conversation are bookmarked |
| `/bookmarks/:kind/:messageId` | PUT DELETE | save; remove |
| `/push/config` | GET | whether push is on, and the key for it |
| `/push/subscriptions` | PUT DELETE | register or forget a browser |

## Files, stickers and previews

[uploads.md](uploads.md), [embeds.md](embeds.md), [soundboard.md](soundboard.md)

| Path | Methods | What |
|---|---|---|
| `/files` | POST | start an upload (tus) |
| `/files/:id` | HEAD PATCH DELETE | how far it is; the next part; cancel |
| `/uploads/:name` | GET | **public.** An uploaded file |
| `/stickers` | GET POST | own stickers |
| `/stickers/:id` | PATCH DELETE | rename; remove |
| `/stickers/:id/collect` | POST | keep a sticker one saw |
| `/stickers/assets/:name` | GET | **public.** The picture of a sticker |
| `/sticker-library` | GET | everything one can send |
| `/sticker-library/packs/:id/items` | POST | add to a private album or one of a space |
| `/sticker-library/packs/:id/items/:itemId` | PATCH DELETE | rename; remove |
| `/spaces/:id/sticker-pack` | POST | the album of a space |
| `/private-sticker-packs` | POST | create an album |
| `/private-sticker-packs/:id` | PATCH DELETE | change; delete |
| `/private-sticker-packs/:id/items/from-favorite` | POST | add an own sticker |
| `/sticker-store/packs` | GET | **public.** Published packs |
| `/sticker-store/packs/:id` | GET | **public.** One of them |
| `/sticker-store/packs/:id/install` | POST DELETE | install; remove |
| `/sticker-store/my-packs` | GET | installed packs |
| `/sticker-packs` | POST | start a pack for the store |
| `/sticker-packs/created` | GET | own packs |
| `/sticker-packs/:id` | GET PATCH DELETE | one's own pack |
| `/sticker-packs/:id/items` | POST | add a picture |
| `/sticker-packs/:id/items/order` | PUT | order them |
| `/sticker-packs/:id/items/:itemId` | DELETE | remove one |
| `/sticker-packs/:id/submit` | POST | ask for a review |
| `/sticker-packs/:id/new-version` | POST | work on the next version |
| `/game-icons` | POST | the icon of a game one plays |
| `/game-icons/assets/:name` | GET | **public.** The icon |
| `/utils/metadata` | GET | what a link leads to |
| `/gif/enabled` | GET | which GIF services are on |
| `/gif/trending` | GET | GIFs |
| `/gif/search` | GET | GIFs |
| `/spaces/:id/soundboard` | GET POST | sounds; add one |
| `/spaces/:id/soundboard/settings` | PATCH | `MANAGE_SPACE` |
| `/spaces/:id/soundboard/:soundId` | PATCH DELETE | rename; remove |
| `/spaces/:id/soundboard/:soundId/play` | POST | play it for the call `{channelId}` |

## Bots and webhooks

[bots.md](bots.md), [webhooks.md](webhooks.md)

| Path | Methods | What |
|---|---|---|
| `/bots` | GET POST | own bots |
| `/bots/search` | GET | bots one can add |
| `/bots/:id` | PATCH DELETE | owner |
| `/bots/:id/spaces` | GET POST | spaces it is in; add it to one |
| `/bots/:id/spaces/:spaceId` | DELETE | take it out |
| `/bots/:id/token` | POST | withdraw all tokens and make one (owner) |
| `/bots/:id/tokens` | GET POST | owner |
| `/bots/:id/tokens/:tokenId` | DELETE | owner |
| `/bots/@me/commands` | GET PUT | the commands of the bot that asks |
| `/commands` | GET | commands one can use in a channel or conversation |
| `/interactions` | POST | use a command |
| `/interactions/:id/respond` | POST | the answer of the bot |
| `/channels/:id/webhooks` | GET POST | `MANAGE_WEBHOOKS` |
| `/channels/:id/webhooks/:webhookId` | PATCH DELETE | `MANAGE_WEBHOOKS` |
| `/channels/:id/webhooks/:webhookId/rotate` | POST | a new address (`MANAGE_WEBHOOKS`) |
| `/webhooks/:id/:token` | POST | **public.** Post through a webhook |
| `/webhooks/:id/:token/slack` | POST | **public.** The same in the form of Slack |

## Games

[games-platform.md](games-platform.md). Rooms are for people who sit in the call of the channel
(`game_voice_required`). A request to a game has at most 8 KiB. The body, the query and `result` are up to
the game.

| Path | Methods | What |
|---|---|---|
| `/channels/:id/games` | GET | the open rooms: `{rooms}` |
| `/channels/:id/games/:gameId/rooms` | POST | open a room: 201 `{roomId, version, features, result}` |
| `/channels/:id/games/:gameId/rooms/:roomId` | GET POST | the state for who asks; do something in the game |
| `/channels/:id/games/:gameId/rooms/:roomId/realtime` | POST | how to connect in real time: `{url, certificate, relay, ticket, stun?}`. For who has the room open |
| `/spaces/:id/games/available` | GET | what members can play |
| `/spaces/:id/games` | GET | all games, and whether they are on in the space (`MANAGE_SPACE`) |
| `/spaces/:id/games/:gameId` | PATCH | `{enabled}` (`MANAGE_SPACE`) |
| `/spaces/:id/games/:gameId/ranking` | GET | `limit` (1 to 50, 25 if it is missing) and `offset` |
| `/games/:gameId/v/:version/assets/{*path}` | GET | **public.** The pages of a game, for its frame |
| `/games/:gameId/icon` | GET | **public** |
| `/games/:gameId/cover` | GET | **public** |
| `/admin/games` | GET POST | installed games; install `{manifestUrl, manifestHash?, optionalPermissions?}` (admins) |
| `/admin/games/preview` | POST | `{manifestUrl}`: what a game is and asks for, before it is installed (admins) |
| `/admin/games/:gameId` | PATCH DELETE | `{autoUpdate?, enabledByDefault?, disabled?, optionalPermissions?}`; remove (admins) |
| `/admin/games/:gameId/update` | POST | look for a newer version; `{permissions?}` agrees to what it asks for (admins) |
| `/admin/games/:gameId/rollback` | POST | back to the version before (admins) |

## The instance

[admin.md](admin.md), [diagnostics.md](diagnostics.md), [uploads.md](uploads.md) for storage and the
sticker store. Everything below `/admin` is for admins (`forbidden`).

| Path | Methods | What |
|---|---|---|
| `/health` | GET | **public.** `{status: "ok", timestamp}` once the server answers |
| `/instance/info` | GET | **public.** Name, version, protocol, source code, what is open |
| `/instance/terms` | GET | **public.** The terms of the server itself |
| `/settings/instance` | GET PATCH | admins |
| `/settings/streaming` | GET PATCH | limits for pictures; changing is for admins |
| `/diagnostics` | POST | **public.** What went wrong in a client |
| `/csp-report` | POST | **public.** What a browser refused to load |
| `/admin/diagnostics` | GET | how much is recorded |
| `/admin/diagnostics/failures` | GET | what went wrong lately, and how often |
| `/admin/users` | GET | accounts |
| `/admin/users/:id` | DELETE | delete one |
| `/admin/users/:id/role` | PATCH | make an admin, or not |
| `/admin/users/:id/reset-password` | POST | a temporary password |
| `/admin/invites` | GET POST | registration invites |
| `/admin/invites/:id` | PATCH DELETE | change; delete |
| `/admin/invites/:id/revoke` | POST | withdraw |
| `/admin/invites/:id/reinstate` | POST | allow again |
| `/admin/invites/:id/redemptions` | GET | who used it |
| `/admin/instance/update-status` | GET | whether there is a newer version |
| `/admin/instance/update` | POST | install it. Answers 202 with the update status |
| `/admin/storage/stats` | GET | what is stored |
| `/admin/storage/orphans` | GET | files nothing shows |
| `/admin/storage/cleanup` | POST | delete them |
| `/admin/storage/cleanup-media` | POST | delete files of old messages |
| `/admin/storage/cleanup-tus` | POST | delete unfinished uploads |
| `/admin/storage/disk` | GET | how full the disk is |
| `/admin/storage/disk/sweep` | POST | make room now |
| `/admin/sticker-packs` | GET | all packs |
| `/admin/sticker-packs/reviews` | GET | packs waiting for a review |
| `/admin/sticker-packs/:id/approve` | POST | publish |
| `/admin/sticker-packs/:id/reject` | POST | send back |
| `/admin/sticker-packs/:id/status` | POST | block or allow again |

## Connections

| Path | Methods | What |
|---|---|---|
| `/ws` | WebSocket | events. Signs in with its first message ([websocket.md](websocket.md)) |
| `/play` | WebSocket | a real-time game for a network that lets no UDP through. Signs in with the ticket of the room as its first message ([games-platform.md](games-platform.md#how-a-connection-comes-about)) |

## What clients must keep

- Repeat a `GET` on its own at most, and only after the wait it was told. Never repeat anything else,
  except a message with a `clientId`: the first request may have worked.
- Send no request of an ended session or to a server that is no longer selected, and drop answers that
  belong to one ([auth.md](auth.md)).
- Handle a code one does not know by its status.

## Where it is

| Path | What |
|---|---|
| `crates/server/src/http/` | one file for each group of routes; `mod.rs` puts them together |
| `crates/server/src/http/{answer,caller,limits}.rs` | the conventions above |
| `crates/protocol/` | bodies, refusals and events |

`scripts/docs.test.mjs` compares the tables here with the routes in the code. How to add a
route is in [server.md](server.md#adding-to-it).
