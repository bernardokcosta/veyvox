# WebSocket

What the server tells clients while they are connected, and what clients can say. Requests that are
answered go over [HTTP](api.md); the WebSocket carries what changes, and small things that need no
answer.

`GET /ws`. Every message is one JSON object with a `type`. Ids are strings and times are milliseconds,
as in [api.md](api.md#conventions). The types are in `crates/protocol/src/event.rs`, for the server and
for all clients.

## Rules

- `ready` has everything a client needs to show the app. After it come only changes.
- Events arrive in the order in which they were stored, the same for everybody. An event is sent only
  after what it says is stored.
- An event may repeat something that is known already: applying it twice changes nothing.
- An event about a channel goes to members who can see it, whether the change came over HTTP or the
  WebSocket.
- The session that caused a change gets the event too.
- A client ignores events and fields it does not know. So does the server with fields.

## Connecting

1. The client opens `/ws` and says who it is within 10 seconds:
   `{"type": "auth", "token": "…", "resumable": true}`.
2. The server answers `ready`, or `error` and closes.
3. Both sides send events until one closes.

A client that is resumable gets a `session` in `ready`. When its connection breaks, the server keeps
the session for 60 seconds and collects what happens. The client comes back with

`{"type": "resume", "token": "…", "session": "…", "seen": 1234}`

and gets `resumed` followed by everything it missed. If the session is over, it gets a new `ready`
instead, and starts from that.

- **`seen`** is how many events the client got since the `ready` of the session, over all its
  connections. `ready`, `resumed` and `pong` do not count; everything else does, `error` too.
- `{"type": "ping", "seen": 1234}` lets the server forget what arrived. A client that never says so
  can only resume while the last 4,096 events and 8 MiB reach back far enough.
- `ping` is answered with `pong` after everything that was waiting. Whoever has the `pong` has every
  event from before the `ping`.
- A new connection for a session replaces the old one, which the server may still believe to be open.
- Without `resumable` the session ends with its connection. Bots and simple programs need not care.

The server pings every 30 seconds with WebSocket pings, which programs answer by themselves, and drops
a connection it has not heard from for a minute. A message of a client can have 256 KiB.

| Close code | Reason | What to do |
|---|---|---|
| 1000 | `signed out` | the token is no good any more: sign in again |
| 1000 | `too slow` | the client did not keep up: connect again |
| 1000 | none | after an `error`, see its code |
| 1012 | `restarting` | connect again in a moment. Sessions do not survive a restart |
| 4409 | none | `bot_token_in_use`: this bot token is connected already. Do not retry in a loop |

**When a connection breaks.** For 5 seconds nothing is shown to others. Then the account appears
offline, if it has no other connection, and what it was doing is cleared. After 60 seconds it also
leaves its call. The extra voice channels of a bot are left after 5 seconds.

## Limits

| Events | At once | Then |
|---|---|---|
| typing, presence, activity, `channel_ack`, `mark_unread` | 60 | 10 a second |
| `bot_voice_sound` | 500 | 250 a second |
| everything else but `ping` | 60 | 10 a second |

These are for the account, over all its connections. Typing has its own so that it never keeps
somebody from leaving a call. Messages, reactions and pokes also have the limits of
[api.md](api.md#limits). A refusal is an `error` with `rate_limited` and `retryAfter`.

## Ready

| Field | What |
|---|---|
| `session` | what to resume with, only if resumable |
| `user` | own account |
| `spaces` | own spaces, each with the channels one sees (`myPermissions`, `lastMessageId`), categories, members, roles and `myPermissions` |
| `dmChannels` | open conversations |
| `folders`, `spaceLayout`, `layoutUpdatedAt?`, `sidebarDms` | the sidebar ([spaces.md](spaces.md#sidebar-layout)) |
| `readStates` | `{channelId, lastReadMessageId}` |
| `unreadCounts`, `unreadMentionCounts` | by channel, see [below](#unread-messages) |
| `voiceStates` | who is in each voice channel |
| `voiceChannelElapsedSeconds` | how long each call has been going on |
| `voiceUserStates` | what each of them has switched on |
| `spaceVoiceStates` | who is muted or deafened by others, by `spaceId:userId` |
| `activeCalls` | calls in one's conversations |
| `userActivities` | what people are doing |
| `supportsPoke`, `supportsGames`, `supportsSendKeys` | always `true`; older clients look for them |
| `terms` | `accepted` with `veyvox` and `server`, and `serverRevision`: what the account accepted and what the server has ([auth.md](auth.md#terms)) |

Notification settings are not in it: `GET /users/@me/notification-settings`.

## What clients say

Refusals come back as `error`. Nothing else is answered.

| Event | Fields | What |
|---|---|---|
| `auth` | `token`, `resumable?` | see above |
| `resume` | `token`, `session`, `seen` | see above |
| `ping` | `seen?` | see above |
| `message_create` | `channelId`, `content`, `replyToId?` | send. Files and `clientId` go over HTTP |
| `message_edit` | `messageId`, `content` | |
| `message_delete` | `messageId` | |
| `dm_message_create` | `dmChannelId`, `content?`, `attachments?`, `replyToId?` | |
| `dm_message_edit` | `messageId`, `content` | |
| `dm_message_delete` | `messageId` | |
| `reaction_add` | `messageId`, `emoji` | in channels and conversations |
| `reaction_remove` | `messageId`, `emoji` | |
| `channel_poke` | `channelId`, `targetUserId` | see [Pokes](#pokes) |
| `typing_start` | `channelId` | shown for 5 seconds |
| `dm_typing_start` | `dmChannelId` | |
| `channel_ack` | `channelId`, `messageId` | read up to this message; never goes back |
| `mark_unread` | `channelId`, `messageId` | unread from after this message on; `"0"` for all |
| `unread_count` | `channelIds` | ask how much is unread |
| `presence_update` | `status` | `online`, `idle` or `dnd` ([activity-presence.md](activity-presence.md)) |
| `activity_update` | `activities` | what one is doing |
| `voice_join` | `channelId` | join a voice channel, leaving any other call ([voice.md](voice.md)) |
| `voice_leave` | | leave the call this session is in, also one in a conversation |
| `voice_status` | `isMuted`, `isDeafened`, `isCameraOn`, `isScreenSharing`, `game?` | what one has switched on |
| `voice_media` | `id`, `request` | about sound and pictures (`crates/protocol/src/media.rs`); `id` comes back with the answer |
| `voice_space_mute` | `userId`, `muted`, `channelId?` | `MUTE_MEMBERS` |
| `voice_space_deafen` | `userId`, `deafened`, `channelId?` | `DEAFEN_MEMBERS` |
| `voice_move` | `userId`, `targetChannelId` | `MOVE_MEMBERS` |
| `voice_disconnect` | `userId`, `channelId?` | `DISCONNECT_MEMBERS` |
| `dm_call_start` | `dmChannelId` | call, or join the call that is going on |
| `dm_call_accept` | `dmChannelId` | |
| `dm_call_reject` | `dmChannelId` | |
| `dm_call_end` | `dmChannelId` | leave the call, or stop ringing |
| `bot_voice_join` | `channelId` | bots only: one of several channels ([bots.md](bots.md)) |
| `bot_voice_leave` | `channelId` | |
| `bot_voice_sound` | `channelId`, `opus` | an Opus packet in base64 |

Moderating somebody in voice needs the permission in the channel they are in and a higher rank
([permissions.md](permissions.md#rank)). `channelId` names one of the channels of a bot.

## What the server says

*Channel* means members who can see the channel, *conversation* the members of a direct conversation,
*own* all sessions of the account, and *acquaintances* friends, people in a common space or
conversation, and the account itself.

### The session

| Event | Fields | To |
|---|---|---|
| `ready` | see above | the session |
| `resumed` | | the session |
| `pong` | | the session |
| `error` | `message`, `code`, `details?`, `retryAfter?`, `dmChannelId?` | the session that asked. `dmChannelId` only for a refused `dm_call_start` or `dm_call_accept` |
| `instance_settings_updated` | `spaceCreationOpen` | everybody |

### Messages

| Event | Fields | To |
|---|---|---|
| `message_created` | `message` | channel |
| `message_updated` | `message` | channel |
| `message_deleted` | `messageId`, `channelId` | channel |
| `channel_poke` | `message` | channel |
| `dm_message_created` | `message` | conversation |
| `dm_message_updated` | `message` | conversation |
| `dm_message_deleted` | `messageId`, `dmChannelId` | conversation |
| `reaction_added` | `messageId`, `reaction` | channel or conversation |
| `reaction_removed` | `messageId`, `userId`, `emoji` | channel or conversation |
| `embeds_resolved` | `messageId`, `channelId`, `embeds` | channel. Previews come after the message ([embeds.md](embeds.md)) |
| `dm_embeds_resolved` | `messageId`, `dmChannelId`, `embeds` | conversation |
| `message_pinned` | `channelId`, `messageId`, `pinnedById`, `createdAt`, `systemMessage` | channel or conversation |
| `message_unpinned` | `channelId`, `messageId` | channel or conversation |
| `pins_ack` | `channelId`, `seenAt` | own |
| `typing` | `channelId`, `userId`, `username` | channel, not who types |
| `dm_typing` | `dmChannelId`, `userId`, `username` | conversation, not who types |
| `dm_typing_stop` | `dmChannelId`, `userId` | the same, once their message arrived |
| `channel_ack` | `channelId`, `messageId` | own |
| `mark_unread` | `channelId`, `messageId` | own |
| `channel_unread_count` | `counts`, `mentionCounts?` | own, or the session that asked |
| `bookmark_added` | `bookmark` | own |
| `bookmark_removed` | `kind`, `channelId`, `messageId` | own |

### Conversations and people

| Event | Fields | To |
|---|---|---|
| `dm_channel_created` | `dmChannel` | whoever now has it open |
| `dm_channel_updated` | `dmChannelId`, `name`, `icon` | conversation |
| `dm_channel_closed` | `dmChannelId` | who hid it or is out of it |
| `dm_member_added` | `dmChannelId`, `user` | conversation |
| `dm_member_removed` | `dmChannelId`, `userId` | conversation |
| `dm_owner_updated` | `dmChannelId`, `newOwnerId` | conversation |
| `sidebar_dms_updated` | `dmChannelIds` | own |
| `presence_update` | `userId`, `status`, `activities?` | acquaintances. Without `activities` they stay as they were |
| `user_updated` | `user` | acquaintances; oneself gets the private fields too |
| `friend_request_received` | `request` | who is asked |
| `friend_request_sent` | `request` | who asked |
| `friend_request_accepted` | `friend`, `requestId` | both, each with the other one as `friend` |
| `friend_request_declined` | `requestId`, `userId` who declined | both |
| `friend_request_cancelled` | `requestId`, `userId` who took it back | both |
| `friend_removed` | `userId` of the other one | both |

### Spaces

| Event | Fields | To |
|---|---|---|
| `space_updated` | `space` | space |
| `space_access_changed` | `spaceId` | space; after a change of an instance admin only them |
| `space_layout_updated` | `layout`, `folders`, `updatedAt?` | own |
| `member_joined` | `spaceId`, `member` | space |
| `member_updated` | `spaceId`, `member` | space |
| `member_left` | `spaceId`, `userId` | space and who left. For oneself: the space is gone or one is out |
| `member_banned` | `spaceId`, `reason` | who is banned |
| `join_request_received` | `request` | members with `MANAGE_SPACE` |
| `join_request_accepted` | `request`, `space` | who asked |
| `join_request_declined` | `request` | who asked |
| `channel_created` | `channel`, `spaceId` | members who can now see it |
| `channel_updated` | `channel`, `spaceId` | channel, each with their own `myPermissions` |
| `channel_deleted` | `channelId`, `spaceId` | who saw it: it is gone, or gone for them |
| `channel_layout_updated` | `spaceId`, `channels`, `categories` | space, each with the channels they see |
| `category_created` | `category`, `spaceId` | space |
| `category_updated` | `category`, `spaceId` | space |
| `category_deleted` | `categoryId`, `spaceId` | space |
| `notification_settings_updated` | `setting` | own |
| `soundboard_updated` | `spaceId` | space |

After `space_access_changed` a client loads the space again: roles, members or what one may do there
are different.

### Calls

| Event | Fields | To |
|---|---|---|
| `voice_state_update` | `channelId`, `userId`, `action` (`join`, `leave`), `channelElapsedSeconds?` | channel or conversation |
| `voice_status_update` | `userId`, `channelId`, and the fields of `voice_status` | channel or conversation |
| `space_voice_state` | `spaceId` and the voice fields of `ready`, for this space | who newly sees calls there, or takes their own call over |
| `voice_space_muted` | `userId`, `channelId`, `spaceId`, `muted`, `botSeat?` | channel |
| `voice_space_deafened` | `userId`, `channelId`, `spaceId`, `deafened`, `botSeat?` | channel |
| `voice_permission_muted` | `userId`, `spaceId`, `channelId?`, `muted` | channel. They may not speak there |
| `voice_roster_move` | `spaceId`, `userId`, `oldChannelId`, `newChannelId`, `channelElapsedSeconds`, `permissionMuted` | who sees both channels, before the `leave` and `join` |
| `voice_moved` | `userId`, `oldChannelId`, `newChannelId` | the session in the call: somebody moved it |
| `voice_disconnected` | `userId`, `channelId`, `reason?` (`displaced`, `rejected`) | the session in the call: it is out |
| `voice_media` | `channelId` and what happened | the session in the call |
| `dm_call_incoming` | `dmChannelId`, `callerId`, `callerName` | conversation, not who calls |
| `dm_call_accepted` | `dmChannelId`, `answeredByUserId` | conversation |
| `dm_call_rejected` | `dmChannelId` | conversation |
| `dm_call_waiting` | `dmChannelId`, `endsAt` or `null` | conversation. Somebody is alone in the call |
| `dm_call_ended` | `dmChannelId` | conversation |
| `soundboard_play` | `channelId`, `spaceId`, `sound` | the call ([soundboard.md](soundboard.md)) |

### Bots and games

| Event | Fields | To |
|---|---|---|
| `interaction_created` | `interaction` | the bot whose command was used ([bots.md](bots.md)) |
| `interaction_ephemeral` | `reply` | only who used it |
| `game_updated` | `channelId`, `gameId`, `roomId`, `roomListChanged?` | channel. Something changed in a room, or its list of rooms ([games-platform.md](games-platform.md#rooms)) |
| `space_games_updated` | `spaceId` | space. Other games can be played there now |

## Unread messages

The server counts when a session starts. From then on **the client counts itself**: one more for every
message that arrives and is not its own, nothing after `channel_ack`. Counting for every reader of
every message would cost the server far more than sending it.

The server says a new number in `channel_unread_count`:

- after `channel_ack` and `mark_unread`, to all own sessions
- for a channel that became visible or readable through its overrides or its category
- when a client asks with `unread_count`

A client asks for what it cannot count: an unread message was deleted or edited, a conversation opened
again, the suppressed mentions of a space changed, a space was joined or its roles changed.

- Not counted: own messages, and system messages in channels. In conversations system messages count,
  except the notice of a pin.
- Counting stops at 100, which means "100 or more".
- `mentionCounts` is for channels: messages that mention the reader by name, by role, or with
  `@everyone`, less what they suppressed in the space. A muted channel still counts. Only the last 500
  unread messages with an `@` are looked at.
- A channel one sees but whose history one may not read is 0. Unknown ids are left out of the answer.

## Pokes

`channel_poke {channelId, targetUserId}` pokes a member. It needs `VIEW_CHANNEL`
(`channel_not_found`) and `SEND_MESSAGES`; the other one has to be in the space (`member_not_found`)
and see the channel (`poke_target_no_access`). 5 at once, then one per 12 seconds.

A poke is stored as a system message with the content
`{"event": "channel_poke", "targetUserId", "targetDisplayName"}` and sent as the event `channel_poke`,
not as `message_created`. It is never unread, alerts nobody but the one who is poked, and cannot be
answered, edited or found by a search. Its author, or somebody with `MANAGE_MESSAGES`, can delete it.
The notice of a pin works the same way in channels.

## What clients must keep

- Reconnect with a growing wait: 1 second, doubling up to 30, and of that a random part between half
  and all, so that not everybody is back at once after a restart.
- A connection whose network is gone does not close by itself for minutes. Send `ping` every 15
  seconds and replace the connection after three without any answer; also ask when the network changes
  or the page becomes visible again.
- After a `ready` that is not the first, treat what is stored as old: messages may have been missed.
  After `resumed` nothing was.
- Whoever was in a voice channel says `voice_join` again after a new `ready`. It takes the call over
  from the old session.
- Do not repeat an event that was refused or whose fate is unknown, such as a message.
- When several devices of one account are connected, one of them is in the call. The others get
  `voice_state_update`, but no `voice_media`.

## Where it is

| Path | What |
|---|---|
| `crates/protocol/src/event.rs` | every event |
| `crates/server/src/ws/` | connections, and what each event of a client does |
| `crates/services/src/hub.rs` | sessions, resuming, who is told |
| `crates/services/src/ready.rs`, `messages/unread.rs` | `ready` and counting |
| `crates/client/src/connection.rs` | the connection of the clients: sessions, waits, pings. It only decides |
| `crates/client/src/link/` | the socket for it, on computers and phones and in a browser |
| `crates/client/src/world/` | what the clients do with each event |

`scripts/docs.test.mjs` compares the tables here with the events in the code. How to add an
event is in [server.md](server.md#adding-to-it).
