# Bots

A bot is an account on this server that a person owns and a program drives. This is the manual for
bot authors. Use an [incoming webhook](webhooks.md) instead if you only need to post into a channel.

General API conventions (errors, ids as strings, times in ms) are in [api.md](api.md); every event
and its fields are in [websocket.md](websocket.md). Small Node examples are in `examples/bots`.

## Rules

- A bot is an ordinary member of the chats it is in: same permissions, same events, shown with a
  Bot badge (`isBot`). The server does not filter what it receives.
- A bot cannot sign in with a password, have friends, invoke slash commands, manage bots, register
  for push, or edit its own profile.
- One open WebSocket per token.
- Deleting a bot deletes its account, including the messages it wrote. Deleting the owner's account
  deletes their bots.

## Creating and managing a bot

Only a person can manage bots (`bots_native_only` for a bot), and only their own
(`bot_not_found`). A bot is `{id, username, displayName, avatarColor, avatar, bio, activity,
requestedPermissions, createdAt}`.

| Route | Body and answer |
|-------|-----------------|
| `GET /api/bots` | `{bots}`, oldest first |
| `POST /api/bots` | `{name}` -> 201 `{bot, token}` |
| `PATCH /api/bots/:id` | `{displayName?, avatar?, bio?, activity?, requestedPermissions?}` -> `{bot}` |
| `DELETE /api/bots/:id` | `{success}` |
| `GET /api/bots/:id/tokens` | `{tokens: [{id, name, createdAt, lastUsedAt}], legacy}` |
| `POST /api/bots/:id/tokens` | `{name?}` (body optional) -> 201 token entry plus `token` |
| `DELETE /api/bots/:id/tokens/:tokenId` | `{success}` |
| `POST /api/bots/:id/token` | reset: revokes all tokens and returns one new `{token}` |

- Name: trimmed and lowercased, 3-32 of `a-z 0-9 _` (`bot_name_invalid`, `username_taken`). It is
  also the first display name. 10 bots per owner (`bot_limit_reached`, `details.max`).
- `displayName`: up to 32, cannot be cleared (`display_name_empty`, `display_name_too_long`).
- `bio`: up to 190 (`bio_too_long`); blank or null clears.
- `activity`: `{type: custom|playing|listening|watching, name (1-128)}` or null
  (`bot_activity_invalid`). Every new connection shows it again. A bot may send `activity_update`,
  which lasts until its next connection.
- `avatar`: the file name of an upload made by the owner (`avatar_url_invalid`); null clears.
- `requestedPermissions`: decimal permission mask of defined bits, `"0"` for none
  (`bot_permissions_invalid`). See [permissions.md](permissions.md).
- A change with nothing in it is `no_fields_to_update`.

## Tokens

- Form `bsb_<id>.<secret>`. Shown once; the server stores only a hash of the secret.
- Send it as `Authorization: Bot <token>` (or `Bearer`), and as `token` in the WebSocket `auth`.
- Up to 5 per bot (`bot_token_limit_reached`); name up to 32 (`bot_token_name_invalid`);
  unknown id `bot_token_not_found`.
- Deleting **any** token, or resetting, ends all of the bot's connections and takes it out of
  voice. Programs using the remaining tokens reconnect.
- A bot brought over from a 1.x install may still use its old session token until it gets its first
  `bsb_` token. From then on only `bsb_` tokens work.

## Getting into chats

| Chat | How |
|------|-----|
| Space | A member with MANAGE_SPACE adds it (any bot of this server), or the bot joins with `POST /api/spaces/join {inviteCode}` |
| Group conversation | A member adds it with `POST /api/dm/:id/members`; the owner of the bot needs no friendship, others get `not_a_friend` |
| 1-on-1 | Anyone opens it with `POST /api/dm {userId}` |

`GET /api/bots/search?q=` (any signed-in account) finds discoverable bots by part of the username
(2-32 characters, 25 results, with `ownerUsername`).

Space routes:

- `GET /api/bots/:id/spaces` (owner) -> `{spaces: [{id, name, icon, botIsMember}]}`: spaces the
  caller can manage, then other spaces the bot is in.
- `POST /api/bots/:id/spaces {spaceId, permissions?}` needs MANAGE_SPACE. Refusals:
  `bot_not_found`, `validation_failed`, `space_not_found`, `missing_permission`, `user_banned`,
  `already_member`, `permissions_invalid`, `bot_permissions_not_requested`,
  `cannot_grant_unowned_permissions`.
- `DELETE /api/bots/:id/spaces/:spaceId`: the bot's owner or a MANAGE_SPACE holder
  (`member_not_found`, `cannot_target_owner`).

### Permissions on invite

`permissions` must be part of what the bot requested and of what the person adding it holds; left
out, it is the overlap of the two. A non-empty grant creates a **managed role** for this bot only,
named after it, just above @everyone. That role cannot be given to others, taken from the bot or
deleted alone (`role_managed_by_bot`); it goes when the bot leaves. Changing
`requestedPermissions` later does not change existing roles. Being removed, kicked or banned also
drops the bot's role assignments, channel overrides and voice moderation in that space.

## Connecting

Open `/ws` and send `{"type":"auth","token":"bsb_...","resumable":true}` within 10 s. The answer is
`ready` (spaces, channels, conversations, voice states, and `session` if resumable).

- A second connection with the **same token** gets an `error` with `bot_token_in_use` and close
  4409; the first stays. Do not retry in a tight loop. Different tokens may connect at the same
  time, and each gets every event.
- The server pings every 30 s and drops a connection it has not heard from for about 60 s.
  Client messages are at most 256 KiB.
- Resume: send `{"type":"ping","seen":<number>}` now and then; after a break send
  `{"type":"resume","token","session","seen"}`. `resumed` means the missed events follow. The
  server keeps the session for 60 s (buffer 4096 events or 8 MiB); otherwise you get a new
  `ready`. Details and the meaning of `seen` are in [websocket.md](websocket.md).
- Close 1012 means the server is restarting.

## Receiving and acting

After `ready` the bot receives what any member does: `message_created`, `message_updated`,
`message_deleted`, `dm_message_*`, reactions, members, `voice_state_update` and so on. Its **own
messages come back too**; skip them by user id. A mention of the bot is `<@its-id>` in the content
(inside code it does not count).

| Action | REST | WebSocket |
|--------|------|-----------|
| Send | `POST /api/channels/:id/messages`, `POST /api/dm/:id/messages` with `{content, attachments?, replyToId?, clientId?}` | `message_create`, `dm_message_create` |
| Edit, delete | `PATCH`/`DELETE /api/messages/:id`, `/api/dm/messages/:id` | `message_edit`, ... |
| React | `PUT`/`DELETE /api/messages/:id/reactions/:emoji`, also in conversations | `reaction_add`, `reaction_remove` |
| History | `GET /api/channels/:id/messages?before=&after=&limit=` (50, max 100) | - |
| Typing | - | `typing_start {channelId}`, `dm_typing_start {dmChannelId}` |
| Files | resumable upload at `/api/files` ([uploads.md](uploads.md)) | - |

A repeated `clientId` returns the first message (200 instead of 201), so a retry cannot post twice.

## Limits

A refusal is `rate_limited` with `retryAfter` (WebSocket: an `error` event). "20, 2/s" means a
burst of 20, then 2 per second.

| What | Limit |
|------|-------|
| Messages, channel and DM together | 12, 2/s |
| New reactions | 20, 5/s |
| Message length | 4000 (`content_too_long`) |
| HTTP reads / writes | 1200 / 600 per minute |
| WebSocket events | 60, 10/s |
| Typing, presence, activity, read marks | a separate 60, 10/s |
| `bot_voice_sound` | 500, 250/s |
| Command registration | 10, then 10 per 5 min |
| Creating bots / changing them / adding to spaces | 5 / 20 / 30 per 15 min |
| Creating tokens, resets / listing and deleting | 5 / 30 per 15 min |
| Bot search | 60, 1/s |

## Slash commands

### Registering

`PUT /api/bots/@me/commands {commands}` replaces the whole list (a command that keeps its name
keeps its id); `GET` returns it. Bot token only (`bot_account_required`). Both answer `{commands}`.

A command is `{name, description, options?, requiredPermissions?}`.

- Names of commands and options: 1-32 of `a-z 0-9 _ -`, unique in their list.
- Description: 1-100. At most 100 commands and 10 value options; required options come first.
- `requiredPermissions`: decimal mask or list of permission names; `"0"` or empty is none.
- A violation is 400 `validation_failed` with `details.field` (for example
  `commands[0].options[1].name`) and `details.reason`.

An option is `{name, description, type, required?, ...}`:

| type | Extra fields | Value sent to the bot |
|------|--------------|-----------------------|
| `string` | `minLength` (0-2000), `maxLength` (1-2000), `choices`, `strictChoices` | string; default 1-2000 |
| `integer` | `minValue`, `maxValue`, `choices`, `strictChoices` | whole number within JavaScript's safe range |
| `number` | `minValue`, `maxValue`, `choices`, `strictChoices` | finite number |
| `boolean` | | true or false |
| `user` | | user id of a member of the chat |
| `channel` | `channelTypes`: `text`, `voice` (required) | channel id (spaces only) |
| `role` | | role id (spaces only) |
| `subcommand` | `options`, `requiredPermissions` | part of the path |
| `subcommand_group` | `options` (subcommands), `requiredPermissions` | part of the path |

- `choices`: 1-25 of `{name (1-100), value}`, values unique and within the option's limits (string
  values 1-100). With `strictChoices` they are the only accepted values; without, suggestions.
- A command holds either value options or subcommands and groups (25), never both. A group holds
  1-25 subcommands; a subcommand holds up to 10 value options. Subcommands and groups take no
  `required`, choices or limits.

### Who sees and invokes

`GET /api/commands?channelId=` or `?dmChannelId=` lists the commands of the bots in a chat, each
with its `bot`. What the caller lacks `requiredPermissions` for is hidden; in conversations,
anything that requires a permission is hidden. Two bots may use the same command name.

`POST /api/interactions {botId, command, subcommand?, options?, channelId | dmChannelId}` -> 201
`{id, expiresAt}` (30, 6/s). The server checks, in order: the caller is a person
(`bots_cannot_invoke_commands`); they are a member of the chat and may write there
(`channel_not_found`, `missing_permission`, `not_dm_member`); the bot is in it (`bot_not_found`);
the command (`command_not_found`) and subcommand path; permissions; every value (`validation_failed`
with `details.field` = `options.<name>`, unknown options refused); and that the bot is connected
(`bot_unavailable`).

### The event

```json
{"type":"interaction_created","interaction":{
  "id":"123","expiresAt":1800000000000,"command":"music","subcommand":["queue","add"],
  "options":{"track":"456"},"resolved":{"users":{},"channels":{},"roles":{}},
  "user":{},"channelId":"789","spaceId":"42"}}
```

`subcommand` is left out when there is none. `resolved` holds the users, channels
(`id, spaceId, name, type`) and roles named in the values. A conversation has `dmChannelId`
instead of `channelId` and `spaceId`. All of the bot's connections get the event.

### Answering

`POST /api/interactions/:id/respond {content?, attachments?, ephemeral?}` -> 201.

- Only the invoked bot (`interaction_not_found`), for 15 minutes (`interaction_expired`), at most 5
  answers (`interaction_responses_exceeded`).
- A public answer is an ordinary message with the same permissions and limits (no `replyToId` or
  `clientId`). A refused one does not count towards the 5.
- `ephemeral: true` is text only (up to 4000), never stored. The invoker's open sessions get
  `interaction_ephemeral {reply: {id, interactionId, command, user, content, createdAt, ...chat}}`;
  it is gone for them after a reload.

## Voice

### Seats

A bot can join like a person (`voice_join`, one channel; DM calls too). This is its **main seat**.
It can also hold **extra seats** with `bot_voice_join {channelId}` and `bot_voice_leave
{channelId}`, 25 seats in total (`bot_voice_limit`).

- `bot_voice_join` needs VIEW_CHANNEL and CONNECT (`channel_not_found`, `not_space_member`,
  `voice_channel_required`, `voice_connect_forbidden`). It does nothing if the bot already has a
  seat there.
- Watch `voice_state_update {channelId, userId, action: join|leave}`; `ready.voiceStates` lists who
  is where.
- When a resumable connection drops, all seats are held for 60 s. A non-resumable one loses extra
  seats after 5 s and the main seat after 60 s. After a new `ready` (not a resume), send
  `bot_voice_leave` before `bot_voice_join` so that the seat belongs to the new connection.
- Revoking tokens, deleting the bot, being removed from the space, losing access or deleting the
  channel ends seats (`voice_disconnected {userId, channelId}`).
- Moderators: mute and deafen on an extra seat are per channel (`voice_space_muted` /
  `voice_space_deafened` with `channelId` and `botSeat: true`), come back when the seat is taken
  again, and are enforced by the server. So is SPEAK (`voice_permission_muted`, with `channelId`
  for an extra seat). Disconnect removes only that seat. A move only moves the main seat
  (`voice_moved`). Self mute and deafen (`voice_status`) apply to the main seat only.

### Sending sound

```json
{"type":"bot_voice_sound","channelId":"789","opus":"<base64 of one Opus packet>"}
```

- Works in any seat of this connection, main or extra, including a DM call
  (`voice_not_connected`, `bot_account_required`). No WebRTC is needed.
- One Opus packet per message (48 kHz). The server plays packets at the pace of their own
  duration and buffers up to 10 s ahead; send roughly in real time. What does not fit, and invalid
  packets, are dropped without an error.
- There is no start or stop message. Stop sending to be silent.
- The limit of 250 packets per second covers all channels: with 20 ms packets that is 5 channels in
  real time, with 60 ms packets 15.
- `examples/bots/voice.mjs` is a radio in several channels at once. `examples/bots/ogg.mjs` reads the
  packets out of an Ogg Opus file, which `ffmpeg` makes from any other.
- If the server has no media server, you get `voice_media {channelId, event: "unavailable"}` and
  the sound goes nowhere. If the media server restarts, the server puts everyone back; keep
  sending.

### Receiving sound

Only the main seat can listen, and it needs WebRTC: a library that speaks the mediasoup client
protocol. Extra seats get `voice_media` events tagged with their channel; ignore them.

Requests are `{"type":"voice_media","id":<number>,"request":...}` (they act on the main seat).
The server sends `{"type":"voice_media","channelId","event":...}`:

| Event | Carries |
|-------|---------|
| `ready` | `rtpCapabilities`, `send` and `receive` transport options, `tracks: [{track, userId, source}]` |
| `answer` | `id` of the request, `data?`, `error?` |
| `track_added`, `track_removed` | tracks coming and going |
| `receiving` | `track`, consumer `id`, `rtpParameters` |

The steps are: take `ready`, create the receive transport, send `listen {rtpCapabilities}`, send
`connect {direction, dtlsParameters}` when the library asks; then every microphone arrives as
`receiving`. A deafened seat hears nothing. The other requests (`restart`, `publish`, `pause`,
`unpublish`, `watch`, `drawing`, `unwatch`) are those of the clients, defined in
`crates/protocol/src/media.rs`.

## Where it is

| Path | What |
|------|------|
| `crates/services/src/bots/` | accounts, tokens, adding to spaces, commands, interactions |
| `crates/server/src/http/{bots,commands}.rs` | routes |
| `crates/server/src/ws/` | connection, resume, events from the client |
| `crates/services/src/hub.rs` | one connection per token |
| `crates/services/src/voice/`, `crates/media/` | seats and sound |
| `crates/protocol/src/` | the shape of every message |
