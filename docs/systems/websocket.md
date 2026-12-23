# WebSocket Protocol Reference

Desktop version is not an admission condition: old and unknown-version shells
use the same authentication and reconnect flow as browsers. The retired desktop
minimum policy no longer emits version errors or closes sockets with code 4406.

The client reports only numeric close codes and reconnect attempt counts to the
serving instance's bounded diagnostics sink, never tokens, payloads, peer URLs or
user ids. This does not alter WS authentication or reconnect rules. See
[diagnostics.md](diagnostics.md).

Endpoint: `GET /ws` (upgrade to WebSocket)
Transport: JSON messages over WebSocket

Client diagnostics distinguish `ws-error` refusals (recognized wire code only)
from transport `ws-closed`/`ws-reconnect` events. A replacement socket's first
`ready` reasserts a live local space voice session through `voice_join`, even
when `voiceStates` still lists it in reconnect grace. Same-socket refreshes and
disconnected Retry intent do not reclaim voice; the server still revalidates
permissions and membership. See [voice.md](voice.md).
Source: `packages/server/src/ws/handler.ts`, `packages/server/src/ws/events.ts`

---

## Client liveness and reconnection

One socket, owned by `useWebSocket`. After it closes, the client reconnects with a backoff of 1 s doubling to 30 s. A socket whose network is gone does not close by itself for minutes, so the client also judges it by its traffic:

- **Heartbeat.** A worker ticks every 15 s and the client sends `ping`. Three ticks in a row without any inbound message replace the socket. Ticks that a stalled page receives in one burst count once.
- **Network change** (`online`, or a different `navigator.connection.type` on Android): without an open socket, connect now. With one, send a `ping` and replace the socket if nothing arrives within 5 s.
- **Page visible again:** the same, but an open socket is asked only when its last message is older than 20 s, and a connection attempt under 5 s old is left alone.

Replacing closes the old socket without waiting for its `onclose`, resets the backoff and connects. Events of the old socket are ignored from then on. The server may still count it as open: the new socket's `voice_join` (space) or `voice_status` (DM call) takes the voice session over from it, so its later close starts no voice grace.

## Auth Flow

1. Client connects to `/ws`
2. Client sends `{ type: 'auth', token: '<jwt>', client?: 'web' | 'desktop' | 'mobile' }` within 10 seconds. `client` is optional; a missing or unrecognised value is read as `web`. The wire type is the `auth` variant of `ClientEvent` in `packages/shared/src/types.ts`, where the field is typed `ClientKind`
3. Server validates token (rejects deleted users, tokens issued before `passwordChangedAt`). A bot account holds one open socket per credential: a second one is answered `error` with `code: 'bot_token_in_use'` and closed with code 4409 ([bots.md](bots.md), "One process per token")

Session JWTs must carry valid native ID/name, issued-at and expiry claims; malformed
signed bodies cannot establish a partial identity. The password cutoff comparison
preserves milliseconds instead of flooring to seconds, matching REST/tus. A
self-service password change disconnects existing sockets after commit; only a
fresh session can authenticate again ([auth.md](auth.md)).
4. Server responds with `ready` event containing full client state
5. Server sets live status from `users.chosen_status`, carries it in `ready.user.status`, and broadcasts `presence_update` to friends + DM co-members + space co-members (`collectProfileBroadcastTargetIds`). Every identity is this instance's local account ID; no S2S presence projection exists.
6. Heartbeat: server pings every 30s (RFC 6455 ping frames), dead connections detected after ~65s

---

## Client → Server

Post-auth non-ping events share bounded account buckets across sockets:
ephemeral typing/activity/presence/read-ack events have burst 60/refill 10/s;
controls and other/unknown events have a separate burst 60/refill 10/s.
Ephemeral saturation cannot exhaust leave/end/mute admission. Reconnecting does
not reset capacity. Ping remains independent. Refusals are coded `rate_limited`
with optional numeric remaining `retryAfter` seconds and call correlation when
supplied; never replay a stale command. Message creates additionally share one
REST/WS channel+DM burst 12/refill 2/s bucket; reactions share burst 20/refill 5/s.
Only refusal of `dm_call_start`/`dm_call_accept` includes call correlation:
`dm_typing_start` and other unrelated DM throttles never carry `dmChannelId` on
the error, so a ringing outgoing call is not cancelled by typing saturation.

Soundboard commands use REST. Server events: `soundboard_updated {spaceId}` to
space members and `soundboard_play {channelId, spaceId, sound}` only to eligible
participants' voice-owning sockets. See [soundboard.md](soundboard.md).

Juno commands also use REST. `ready.supportsJuno` is an optional per-origin
capability (true on this server). `juno_updated {channelId}` uses the ordinary
VIEW_CHANNEL-filtered channel audience and contains no cards; only the active
voice session refetches its private view. Server restart ends ephemeral tables;
reconnect ready invalidates the client's previous view. See [juno.md](juno.md).

Game plugin commands also use REST ([games-platform.md](games-platform.md)).
`ready.supportsGames` advertises plugin-platform support (`true` on this server).
`game_updated {channelId, gameId, roomId, roomListChanged?}` is delivered via
`sendToChannel` (`VIEW_CHANNEL`-filtered) to invalidate active room snapshots
and voice-channel room lists without leaking private game state.
`space_games_updated {spaceId}` is broadcast to space members whenever an
instance admin installs/updates/removes a game (or changes `enabledByDefault`)
or a space admin toggles a game in Space Settings, refreshing `GamesPicker` live.

### Messages
| type | fields | notes |
|------|--------|-------|
| `message_create` | channelId, content, replyToId? | SEND_MESSAGES perm; MENTION_EVERYONE for content with `@everyone`, `@here` or a role token (permissions.md, "Mass mentions"); `replyToId` must name a message a member wrote in the same channel |
| `message_edit` | messageId, content | author only; MENTION_EVERYONE when the edit adds a mass mention the message did not have; a system message cannot be edited (`error` with `system_message_immutable`) |
| `message_delete` | messageId | author or MANAGE_MESSAGES |
| `channel_poke` | channelId, targetUserId | VIEW_CHANNEL and SEND_MESSAGES; 5 a minute per actor. See "Channel pokes" |
| `typing_start` | channelId | 5s auto-expire |

### DM Messages
| type | fields | notes |
|------|--------|-------|
| `dm_message_create` | dmChannelId, content?, attachments?, replyToId? | member; same-DM reply target; shared actor-scoped message-create policy above, after validation |
| `dm_message_edit` | messageId, content | member, author only; a system message cannot be edited |
| `dm_message_delete` | messageId | member, author only |
| `dm_typing_start` | dmChannelId | 5s auto-expire |

`dm_message_create` first counts against its rate limit: the REST route's numbers (`utils/dmMessageRateLimit.ts`), keyed on the address the socket connected from (`request.ip` of the upgrade, recorded in `ws/socketAddress.ts`, so it follows `TRUSTED_PROXY_HOPS` as the HTTP limiter does), in a counter of its own. `DISABLE_RATE_LIMITS` switches it off. The three DM message events run the REST routes' checks (`utils/dmMessageRules.ts`), so they refuse what the routes refuse, in the same order and with the same codes (dm-system.md, "Message Operations"), `recipient_deleted` in a 1-on-1 whose partner was deleted included. A missing `dmChannelId` or `messageId` is `validation_failed`. Each refusal is an `error` with its code, and `details` where the code has placeholders, sent to the socket that sent the event and not to the user's other sessions (they did not act, and the client shows a coded error as a toast); nothing is stored, broadcast or relayed. The web client sends these actions over REST, not over these events.

### Reactions (space + DM, auto-detected)
| type | fields | notes |
|------|--------|-------|
| `reaction_add` | messageId, emoji | ADD_REACTIONS perm (space). `emoji` is a native emoji or a sticker token (`sticker:<asset URL>`, uploads.md "Personal stickers"). One reaction per user and emoji: a repeat stores and announces nothing. The client also skips a held or in-flight reaction |
| `reaction_remove` | messageId, emoji | own reactions only |

### Read State
| type | fields | notes |
|------|--------|-------|
| `channel_ack` | channelId, messageId | mark read up to message |
| `mark_unread` | channelId, messageId | `'0'` to clear all |

### Presence & Activity
| type | fields | notes |
|------|--------|-------|
| `presence_update` | status: online/idle/dnd | stored as the user's chosen status and published while connected; same path as `PATCH /api/users/@me { status }` (activity-presence.md "DB Persistence") |
| `activity_update` | activities: Activity[] | rate-limited 3s (an update publishing fewer activities than held is exempt), respects showActivity; optional `playback` per activity; the server advances stored `playback.positionMs` by the time held when it builds `ready` / friendship snapshots |

### Voice (Space Channels)
| type | fields | notes |
|------|--------|-------|
| `voice_join` | channelId | one room per user enforced |
| `voice_leave` | (none) | leaves the user's current voice channel or DM call |
| `voice_status` | isMuted, isDeafened, isCameraOn, isScreenSharing | server enforces space/permission mute |

### Voice Moderation
| type | fields | permission |
|------|--------|------------|
| `voice_space_mute` | userId, muted, channelId? | MUTE_MEMBERS |
| `voice_space_deafen` | userId, deafened, channelId? | DEAFEN_MEMBERS |
| `voice_move` | userId, targetChannelId | MOVE_MEMBERS |
| `voice_disconnect` | userId, channelId? | DISCONNECT_MEMBERS |

`channelId` names one seat of a bot (`bot_voice_join`): mute, deafen and disconnect then act on that channel's seat only, with the bit checked in that channel (bots.md, 5c). Without it, or for a person, they act on the target's one voice room as before.

All four also need the actor to outrank the target (permissions.md, "Role hierarchy"); a refusal is an `error` with `code: 'role_hierarchy'`.

### DM Calls
| type | fields | notes |
|------|--------|-------|
| `dm_call_start` | dmChannelId | 60s ring timeout. Joins an existing call for a member not in it; otherwise `dm_call_in_progress` on the sending socket. A nonmember gets `not_dm_member`, a missing ID `validation_failed` |
| `dm_call_accept` | dmChannelId | ringing→active; later accepts join. Socket-only refusals: `dm_call_not_found`, `not_dm_member`, `validation_failed`, correlated by the supplied local ID |
| `dm_call_reject` | dmChannelId | 1-on-1: ends the call. Group: stops only the sender's ring; ends an unanswered call when all ringees decline. Ignored from the caller or a participant |
| `dm_call_end` | dmChannelId | 1-on-1: ends the call. Group: removes only the sender; an unanswered caller cancels, and an active call ends with its last participant. Ignored from an uninvolved member |

### System
| type | fields |
|------|--------|
| `auth` | token |
| `ping` | — (gets `pong`) |

---

## Server → Client

### System
| type | fields | scope |
|------|--------|-------|
| `ready` | (see Ready Payload below) | user |
| `pong` | — | user |
| `error` | message, code?, details?, dmChannelId?, retryAfter? | existing localized error; actionable throttles carry `rate_limited` and remaining seconds; DM/call/poke refusals go to the sending socket, preserving call correlation |
| `instance_settings_updated` | spaceCreationOpen: boolean | all connected users on this instance (broadcast when an admin changes `spaceCreationOpen` via `PATCH /api/settings/instance`) |

### Messages
| type | fields | scope |
|------|--------|-------|
| `message_created` | message: MessageWithUser | channel (VIEW_CHANNEL). The message carries `mentionEveryone` and `mentionRoleIds`, the mass mentions the space allowed (permissions.md, "Mass mentions"); clients alert on mass mentions from these alone. A webhook's message has `webhookId`, `webhookName` and an author that is not an account (webhooks.md) |
| `message_updated` | message: MessageWithUser | channel (VIEW_CHANNEL) |
| `message_deleted` | messageId, channelId | channel (VIEW_CHANNEL) |
| `message_pinned` | channelId, messageId, pinnedById, createdAt, systemMessage | channel (VIEW_CHANNEL) or DM members; see "Pins" |
| `message_unpinned` | channelId, messageId | channel (VIEW_CHANNEL) or DM members |
| `pins_ack` | channelId, seenAt | user (multi-tab sync); see "Pins" |
| `typing` | channelId, userId, username | channel (VIEW_CHANNEL, excludes sender) |
| `reaction_added` | messageId, reaction (includes user) | channel (VIEW_CHANNEL) |
| `reaction_removed` | messageId, userId, emoji | channel (VIEW_CHANNEL) |
| `embeds_resolved` | messageId, channelId, embeds[] | channel (VIEW_CHANNEL) |
| `channel_poke` | message: MessageWithUser (`type: 'system'`) | channel (VIEW_CHANNEL); see "Channel pokes" |

In a space channel every event above is emitted with
`connectionManager.sendToChannel`, from the REST route and from the WebSocket
handler alike, so both paths reach the same audience. (`reaction_added` and
`reaction_removed` are reused on the DM path, where they go out with
`sendToDmMembers`.) See permissions.md, "Broadcast audience".

#### Channel pokes

A member pokes another member in a space channel: the web client offers Poke
when the viewer right-clicks a message author's avatar or name. The instance
hosting the space handles it (`ws/channelPoke.ts`); a poke is never relayed
to a peer, and DMs have none.

**Capability.** `ready.supportsPoke` is `true` from an instance that handles
`channel_poke`. The client keeps it per origin (`stores/channelPokeStore.ts`)
and offers Poke only for messages from an origin that said so. A 1.10.0 or
older instance sends no flag, so its messages get no Poke. On any instance,
the author menu also has no Poke in DMs, without SEND_MESSAGES, on a message
still sending, or on the viewer's own message. It may still offer Mention, which only writes into the composer and
sends nothing; with neither item, right-clicking the author opens the message
menu (permissions.md, the author right-click row).

**Checks**, in order, each refused with an `error` and its code on the
sending socket only, storing and sending nothing:

| Refusal | Code |
|---------|------|
| `channelId` or `targetUserId` is not a string | `validation_failed` |
| no such channel, or the actor lacks VIEW_CHANNEL there | `channel_not_found` |
| the actor lacks SEND_MESSAGES there | `missing_permission` (`details.permission` = `SEND_MESSAGES`) |
| the target has no member row in the space (an instance admin who never joined included) | `member_not_found` |
| the target lacks VIEW_CHANNEL there | `poke_target_no_access` |
| the actor poked 5 times in the last minute | `rate_limited` |

Both IDs are local: the actor is the authenticated socket's user, the target is the `userId` of the
message the client right-clicked. Anything else the event carries is
ignored. The limit is a fixed window of 5 per 60 seconds per actor row,
across every channel and target (`CHANNEL_POKE_RATE_LIMIT`), on top of the
per-user limit on every event; a refused poke is not counted.
`DISABLE_RATE_LIMITS` switches it off.

**Stored row.** A poke is stored as a channel message with `type: 'system'`
(database.md, "messages"), authored by the actor, whose content is
`{ event: 'channel_poke', targetUserId, targetDisplayName }`
(`@veyvox/shared/src/channelSystemEvents.ts`, which holds the parser).
`targetDisplayName` is the target's nickname in the space, else their account
name without the instance (`dmSystemName`), at the time of the poke.

**Delivery.** After the row is stored, one `channel_poke` event carries it,
hydrated like any channel message, to everyone with VIEW_CHANNEL
(`sendToChannel`). It is not sent as a `message_created`: a client from
before pokes ignores an event type it does not know, where a
`message_created` would mark the channel unread, play the message sound and,
on the `all` notification level, raise a notification showing the JSON. No
`channel_unread_count` follows it.

**A passive row.** A system row is not something a member wrote
(`userWrittenMessages()`): it does not count as unread, does not move the
last message id in `ready` (so it never makes a channel unread), is left out
of channel search, cannot be replied to, and cannot be edited
(`system_message_immutable`). It carries no mass mention stamps, whatever
names it records. It can be deleted like any message, by the actor or with
MANAGE_MESSAGES.

**Client.** The author menu sends `channel_poke` to the space's instance
(`wsSend` with its origin); when that socket is closed it shows
`chat:poke.disconnected` instead, and a refusal shows as the coded error's
toast. A `channel_poke` event adds the row to the timeline through
`chatStore.addRealtimeMessage`, which keeps channel system rows out of
`realtimeMessageEvents`, so no sound, notification or unread dot follows. The
row renders as `ChannelSystemMessage`: "{actor} poked {target}", both named
through `spaceMemberName` from the space's roster like every other surface of
the space, the stored name used only for a target no longer in it. Content
the client does not know renders "System message". Then, for a viewer of the
channel on that origin, the target's newest avatar in the message list
(`data-poke-user`) shakes and a pointing hand slides in
(`components/chat/channelPoke.ts`). The cue does not play with reduced
motion, nor, unless the viewer is the actor, in DND or in a channel that is
muted or set to `nothing`. Loading history never plays it. An older client
shows a stored poke as "System message" when it loads history.

#### Pins

The pin events serve channels and DMs alike: `channelId` is the channel's id
or the DM's. The routes are in api.md, "Pins".

**The notice.** A new pin stores a system row authored by the pinner with the
content `{ event: 'message_pinned', messageId }`, in the same transaction, and
`message_pinned` carries it hydrated as `systemMessage` (`MessageWithUser`
or `DmMessageWithUser`). As with a poke it is never sent as a
`message_created` or `dm_message_created`, and no `channel_unread_count`
follows it. It is passive in both places: no unread, sound or notification.
Pinning a pinned message again and unpinning store nothing. The row stays
when the message is unpinned or deleted; its jump then says the message is
not available.

**Client.** The event adds the row to the timeline and refreshes the board
for the previews. A conversation the client does not list, such as a DM the
user closed, ignores it. `PinnedSystemRow` renders "{actor} pinned a
message", where "a message" jumps to it.

**Unseen pins.** The pin button shows a dot while the board holds a pin newer
than `seenAt` that somebody else made (`hasUnseenPins` in `chatStore`).
Opening the panel acknowledges the newest pin shown, and `pins_ack` clears
the dot in the user's other sessions. `seenAt` comes with the board, which
loads when a conversation opens; there is no mark in the sidebar.

### DM Messages
| type | fields | scope |
|------|--------|-------|
| `dm_message_created` | message: DmMessageWithUser | DM members |
| `dm_message_updated` | message: DmMessageWithUser | DM members |
| `dm_message_deleted` | messageId, dmChannelId | DM members |
| `dm_typing` | dmChannelId, userId, username | DM members (excludes sender) |
| `dm_typing_stop` | dmChannelId, userId | DM members (excludes typer) |
| `dm_embeds_resolved` | messageId, dmChannelId, embeds[] | DM members |

### Read State
| type | fields | scope |
|------|--------|-------|
| `channel_ack` | channelId, messageId | user (multi-tab sync) |
| `mark_unread` | channelId, messageId | user (multi-tab sync) |
| `channel_unread_count` | counts: Record<channelId, number>, mentionCounts?: Record<channelId, number> | user; follows the event that moved the count, on the same socket (see "Unread counts") |

#### Unread counts

The sidebar badges of direct conversations show how many messages are unread,
those of spaces how many of them mention the user; the rest of a space's unread
messages are only its dot. The instance that hosts a channel or DM counts it, and the client
keeps the counts per origin (`stores/unreadCountStore.ts`).

**What is counted.** Messages after the user's persisted read cursor
(`read_states`), leaving out the user's own. Ids are compared as numbers
(`CAST(id AS INTEGER)`), because snowflakes grew a digit in late 2024 and
grow another in 2031. A space channel is counted only when the user has
VIEW_CHANNEL and READ_MESSAGE_HISTORY there (or ADMINISTRATOR); a DM only
while the user is an open member of a conversation that is not deleted.
Deleted messages are gone from the table and drop out of the next count.
DM system messages count like any other message, as they do for the
unread dot, except pin notices. A space channel's system rows (pokes, pin
notices) do not count, as they do not move the unread dot (see "Channel
pokes" and "Pins").

**The cap.** A count stops at 100, which reads "100 or more". The badges
show anything above 99 as "99+", and a sum of capped counts reaches 100
exactly when the real sum does. The cap also bounds the work: a count
walks at most 100 entries of `idx_messages_channel_unread` or
`idx_dm_messages_channel_unread` (database.md), however long the channel.

**Mentions.** Next to the count of a space channel goes the number of its unread
messages that mention the user (`countChannelMentions`): `<@id>`, a role they
hold, `@everyone` or `@here`, less what they suppressed in the space. It is the
rule the alerts use (`mentionReaches`, `packages/shared/src/messageAlerts.ts`),
except that a level or a mute does not change the number. A webhook's mentions are
those stored on delivery. The query reads at most the 500 newest unread messages
that contain an `@`, from `idx_messages_channel_mentions`, which holds only those,
so a long backlog without mentions costs one lookup. It runs for a new message only
when that message can mention the user, and for `ready` only in channels with
something unread. Direct conversations have no mention count.

**Snapshot.** `ready.unreadCounts` holds an entry for every countable space
channel and open DM in the payload, zero included. The client replaces that
origin's counts with it on every `ready`. It reuses the permissions and read
states the payload already loaded.

**Follow-ups.** `ConnectionManager.sendToUser` sends a `channel_unread_count`
with the user's new count right after these events, on the same sockets, so
the count never runs ahead of or behind the event it belongs to
(`unreadCountFollowUp`, `ws/channelUnreadCounts.ts`):

| Event | Why the count moved |
|-------|---------------------|
| `message_created`, `message_deleted` | a message after the cursor came or went |
| `dm_message_created`, `dm_message_deleted` | the same, in a DM |
| `channel_ack`, `mark_unread` | the local persisted cursor moved |
| `channel_updated` | the user's access may have changed |
| `dm_channel_created` | a DM opened or reopened with messages already in it |
| `message_updated` | mentions only: an edit of an unread message added or removed one |
| `notification_settings_updated` | mentions only: the space's suppressed mentions changed |

`counts` and `mentionCounts` each list only the channels whose number may have moved.

A channel fan-out (`sendToChannel`, the visibility broadcast in
`routes/channels.ts`) passes the permissions it computed to choose the
audience, so a follow-up costs one read-state lookup and one bounded count
per recipient. `sendToSpace` events are never followed. A new channel has
nothing to count, and a deleted channel or closed DM leaves the sidebar
with its row, so neither is followed.

**Client.** `SpaceUnreadBadge` sums the mentions in the space's channels;
`SidebarDms` shows the count of each conversation. Both use only channels in `chatStore.unreadChannels`, so the badge and the unread dot
agree. A muted space keeps its badge in a quieter colour (sounds.md,
"Notification settings").

**Older releases.** An instance on 1.9.1 or earlier sends no
`unreadCounts`; the client then holds no counts for that origin and shows
the unread dot alone. A client on 1.9.1 or earlier ignores
`channel_unread_count` and the extra `ready` field.

**Known limits.** A channel that becomes visible through a role change
(`space_access_changed`) or a space joined mid-session has no count until
its next follow-up or the next `ready`; its unread dot shows meanwhile.

### Presence & Activity
| type | fields | scope |
|------|--------|-------|
| `presence_update` | userId, status, activities? | friends + DM/space co-members, plus self for multi-tab status/activity changes. Local account IDs only; absent activities leave the current list, empty clears it. Built by `presenceUpdateFor`/`presenceUpdateEvent`. Friendship acceptance sends each side the other's current snapshot |
| `user_updated` | user | user |

### Space / Channel Management
| type | fields | scope |
|------|--------|-------|
| `space_updated` | space | space |
| `member_joined` | spaceId, member: MemberWithUser | space |
| `member_updated` | spaceId, member: MemberWithUser | space |
| `member_left` | spaceId, userId | space |
| `member_banned` | spaceId, reason | user (banned) |
| `channel_created` | channel, spaceId | space |
| `channel_updated` | channel, spaceId | space |
| `channel_deleted` | channelId, spaceId | space |
| `category_created` | category, spaceId | space |
| `category_updated` | category, spaceId | space |
| `category_deleted` | categoryId, spaceId | space |
| `channel_layout_updated` | spaceId, channels[], categories[] | space |
| `space_access_changed` | spaceId | space; one user for an instance admin change |
| `space_games_updated` | spaceId | space (when instance or space game availability changes; see [games-platform.md](games-platform.md)) |
| `game_updated` | channelId, gameId, roomId, roomListChanged? | channel (VIEW_CHANNEL; notifies room snapshot / room list changes; see [games-platform.md](games-platform.md)) |
| `space_layout_updated` | layout[], folders[], updatedAt? | user |
| `sidebar_dms_updated` | dmChannelIds: string[] | user; the conversations kept in the space sidebar, in order (dm-system.md) |
| `notification_settings_updated` | setting: NotificationSetting | user (all of their sockets on this instance) |

`notification_settings_updated` follows every successful
`PATCH /spaces/:spaceId/notification-settings` and
`PATCH /channels/:channelId/notification-settings` (api.md, "Notification
settings"), including to the socket of the session that made the change. It
names the instance's own ids; the client files it under the origin of the
socket that delivered it, which is the instance that hosts the space
(`notificationSettingsStore.apply`), and keeps the newer `updatedAt` when
several sources disagree. A setting with `level` null, `muted` false and no suppress flag was
cleared. Space settings carry `suppressEveryone` and `suppressRoles`;
an old client ignores them. Clients load the full list with `GET /users/@me/notification-settings`
when each instance's `ready` arrives; the `ready` payload itself does not
carry it. Mixed versions: an old client ignores the event; a new client on an
old server gets a 404 from the list route, logs it and uses the defaults.

`member_updated` follows every successful `PATCH /spaces/:id/members/:uid`
(a nickname, a role set or both) and carries the member row the route
answered: `nickname`, and `roles` with display fields only (permissions.md,
"Who receives role and override data"). The client applies it only when the
space with that id and the origin of the socket that delivered it is the
loaded space (`applySpaceMemberUpdate` in `stores/spaceMemberUpdates.ts`), and
takes only `nickname` and `roles` from it; the user row and presence have
their own events. The HTTP answer goes through the same function. Mixed
versions: an older client ignores the event; an older server does not send
it, and its role changes still arrive through `space_access_changed`.

`space_access_changed` follows any change to the space's roles or to a
member's roles: `POST`, `PATCH`, `DELETE /spaces/:id/roles[/:rid]`,
`PATCH /spaces/:id/members/:uid`, `POST`/`DELETE /spaces/:id/members/:uid/roles`.
It also follows `PATCH /spaces/:id/transfer-ownership` (sent to the space,
after `space_updated`; the former and the new owner are the members whose own
permissions changed), and `PATCH /admin/users/:id/role` when the admin flag
changes: an instance admin holds every permission in every space on the
instance, so that user alone is sent one event for each space they belong to
(`ConnectionManager.announceUserAccessChange`), followed by the
`space_voice_state` they can see there now. What the receiver may see or do
there, and how the roles and members look, may be different now. The client
refetches the space's detail from its own instance with `loadSpaceDetail(spaceId, { quiet: true })`: no loading state
(no skeleton) and no message cache touched. One action can send several of
these events (a member role edit, quick role moves), and their refetches can
answer out of order; which load lands, and what lands for a space that is
not open, is in spaces.md ("Client Load State"). Every channel the detail lists
goes through `upsertChannel`, and a channel of that space it no longer lists
goes through the `channel_deleted` path, which also closes it when it is
open (`refreshSpaceAccess` in `hooks/useWebSocket.ts`). The detail carries no
voice presence, so the members whose own permissions the change may reach
(the member whose roles changed; the holders of a changed or deleted role;
everyone for @everyone; nobody for a new role; the former and the new owner)
are each sent a
`space_voice_state` right after the event, built by `pushSpaceVoiceState`
exactly as for a mid-session join (below): a voice channel a member just
gained shows who is in it at once (`ConnectionManager.announceSpaceAccessChange`).
These routes used to
push a whole `ready` instead, which every client handles as a reconnect.
Mixed versions: an old client connected to a new server ignores the event
and misses live role changes in that space until it reconnects; a new client
connected to an old server still gets the old `ready` push.

An `error` that carries a `code` is the refusal of something the user just
did (`role_hierarchy` from the voice moderation events, `dm_call_in_progress`,
`not_dm_member` and `validation_failed` from `dm_call_start`, `dm_call_not_found`,
`not_dm_member` and `validation_failed` from `dm_call_accept`, and the DM
message events (see "DM Messages")); the client shows it as a warning
toast in the user's language (`describeErrorCode`, with the event's `details`). An `error` without a code
is only logged. An `error` with a `dmChannelId` equal to the DM the client is
calling also clears the calling state (`outgoingCall`), which stops the outgoing
ring and releases its pre-armed microphone if no active or connecting room
uses it. A `dm_call_not_found` or `not_dm_member` naming the call the client is
in takes the client out of that call (`teardownDmCall`). Terminal DM events do
not clear other DMs' slots or disconnect a space call. This is client teardown
only; the wire events and native DM IDs are unchanged.

After locally canceling, hanging up or declining a DM call, the client
blocks starting, joining or accepting another call in that same DM until signaling
acknowledges a `ping` sent immediately after `dm_call_end` or `dm_call_reject`.
The current server handles these commands
and sends any resulting terminal events synchronously before replying to
the next ping. Heartbeat and cancellation pings share the socket's FIFO
sequence so a previous heartbeat cannot unlock the retry early. The fence
is local, per DM and per socket: other DMs remain available, and replacing
the socket retires it along with that socket's callbacks. No action is queued:
the next valid click is what pre-arms the microphone. This deliberately
reuses the current protocol rather than introducing a call ID or using a
timer that cannot distinguish an old echo from a current terminal event.

### DM Channel Management
| type | fields | scope |
|------|--------|-------|
| `dm_channel_created` | dmChannel | user |
| `dm_channel_closed` | dmChannelId | user |
| `dm_member_added` | dmChannelId, user | DM members |
| `dm_member_removed` | dmChannelId, userId | DM members |
| `dm_owner_updated` | dmChannelId, newOwnerId | DM members |

### Voice
| type | fields | scope |
|------|--------|-------|
| `voice_state_update` | channelId, userId, action: join/leave, channelElapsedSeconds? | space |
| `voice_status_update` | userId, channelId, isMuted, isDeafened, isCameraOn, isScreenSharing | room |
| `space_voice_state` | spaceId, voiceStates, voiceChannelElapsedSeconds, voiceUserStates, spaceVoiceStates | the joining user, or a member whose access changed. Scoped per-space voice-presence snapshot pushed when a user joins a space mid-session, after `space_access_changed` (see below), and to each member who can see a voice channel after an override on it or its category changed or it moved to another category (spaces.md, "Channel/Category Permission Overrides"). |
| `voice_space_muted` | userId, channelId, spaceId, muted, botSeat? | space (`botSeat: true`: the mute is that bot seat's only; snapshots key it `spaceId:botId:channelId`) |
| `voice_space_deafened` | userId, channelId, spaceId, deafened, botSeat? | space (`botSeat: true`: as above) |
| `voice_permission_muted` | userId, spaceId, channelId?, muted | space (`channelId` only for a bot seat: the mute is that channel's alone) |
| `voice_moved` | userId, oldChannelId, newChannelId | target's bound voice socket |
| `voice_roster_move` | spaceId, userId, oldChannelId, newChannelId, channelElapsedSeconds, permissionMuted | viewers with access to both channels |
| `voice_disconnected` | userId, channelId, reason? | user (target) |

Move frames arrive before the legacy `leave`/`join` deltas. New clients apply
both roster changes together and ignore the now-redundant source leave.
Viewers who can see only one channel receive only its delta.
Disconnect reasons: `'displaced'` (new tab) or `'session_closed'`.

### DM Calls
| type | fields | scope |
|------|--------|-------|
| `dm_call_incoming` | dmChannelId, callerId, callerName | DM members except caller; no credentials |
| `dm_call_accepted` | dmChannelId, answeredByUserId | Every accept, including late join. Answerer is derived from authentication, never client input. Only that user's other sessions stop ringing; another group member may still answer |
| `dm_call_rejected` | dmChannelId | DM members on termination; only the decliner's sessions for a continuing group call |
| `dm_call_ended` | dmChannelId | DM members; preceded by participant leave events. Correlates only by local DM ID |

Voice credentials are fetched privately through `POST /api/livekit/token`, never
included in `ready` or call events. DM room names are `dm-<local channel ID>`;
the private database pair key is not a room name or wire field.

### Social
| type | fields | scope |
|------|--------|-------|
| `friend_request_received` | request | user (target) |
| `friend_request_accepted` | friend, requestId | user (requester) |
| `friend_request_declined` | requestId, userId | user (requester) |
| `friend_request_cancelled` | requestId, userId | user (target) |
| `friend_removed` | userId | user |

### Discovery
| type | fields | scope |
|------|--------|-------|
| `join_request_received` | request | space (managers) |
| `join_request_accepted` | request, space | user (requester) |
| `join_request_declined` | request | user (requester) |

---

## Ready Payload

Since 1.15.2, space objects in `ready`, `space_updated` and
`join_request_accepted` omit the retired `directoryListed` field. Existing
listing columns remain inert; invitations/approval and permission-filtered
space payloads are otherwise retained. No discovery subscription remains.

```typescript
{
  type: 'ready',
  user: User,
  spaces: SpaceWithChannelsAndMembers[], // channels and categories carry isPrivate (permissions.md, "Private channels and categories")
  dmChannels: DmChannel[],
  folders?: SpaceFolder[],
  spaceLayout?: SpaceLayoutItem[] | null,
  layoutUpdatedAt?: number,
  voiceStates?: Record<channelId, userId[]>,
  voiceChannelElapsedSeconds?: Record<channelId, number>,
  voiceUserStates?: Record<string, { isMuted, isDeafened, isCameraOn, isScreenSharing }>,
  spaceVoiceStates?: Record<string, { spaceMuted, spaceDeafened, permissionMuted }>,
  readStates?: ReadState[],
  supportsPoke?: boolean,          // true from an instance that handles channel_poke (see "Channel pokes"); absent before
  supportsSendKeys?: boolean,      // true from an instance that recognises a repeated message POST by its clientId (api.md, "Repeating a send")
  supportsGames?: boolean,         // true from an instance running the game plugin platform (see games-platform.md)
  unreadCounts?: Record<channelId, number>, // unread messages per countable space channel and open DM, capped at 100 (see "Unread counts")
  unreadMentionCounts?: Record<channelId, number>, // of those in a space channel, how many mention the user
  sidebarDms?: string[],           // DM channels kept in the space sidebar, in order
  activeCalls?: ActiveCallInfo[],  // local DM IDs, caller/participants/state/startedAt only
  userActivities?: Record<userId, Activity[]>,  // space members, DM members and friends; keys are this instance's row ids
}
```

**Roles:** each space's `roles` carry their display fields for every member and their `permissions` only when the user holds `MANAGE_ROLES` there; `members[].roles` carry display fields only. The payload has no override rows; the user's own permissions are `myPermissions` on the space and on each channel. The same shaping applies to the `space` in `join_request_accepted` (permissions.md, "Who receives role and override data").

**Native DMs:** `dmChannels` and `activeCalls` contain only the authenticated
user's local memberships. `readStates` is filtered to visible channels and DMs;
connecting never bootstraps a missing DM read cursor to the newest message.
No peer registry, approval counts or alternate identity maps are sent.

**Voice-state assembly:** `voiceStates` / `voiceChannelElapsedSeconds` / `voiceUserStates` / `spaceVoiceStates` for each of the user's spaces are produced by `ConnectionManager.buildSpaceVoiceState(spaceId, userId)` — the single source of truth shared with the mid-session join push (see below). `voiceChannelElapsedSeconds` is a whole-second duration computed from the in-memory `VoiceRoom.startedAt`; clients advance that duration from receipt time, so server/client clock skew cannot change the value. It disappears when the room becomes empty. Because rooms are intentionally in-memory, a server restart clears both occupancy and its duration until participants reconnect; this is not persisted to the database. Voice presence is VIEW_CHANNEL-filtered per `computePermissions`: a user is never told who occupies a voice channel they cannot see.

### Mid-session space join — `space_voice_state` push

**Client: one session per socket.** The web client treats the first `ready` of a socket as a new session (it may follow a gap, so the message cache of that origin is refetched) and any later `ready` on the same socket as a state refresh that leaves the message cache alone. See docs/systems/message-list.md, "Reconnects and refresh readies".

The `ready` payload is the **only** carrier of voice presence at connect time. When a user joins a space *mid-session* (invite or join-request approval) without reloading, they would otherwise see empty voice channels until a refresh, because `member_joined` carries no voice state and `GET /api/spaces/:id` (the channel-sidebar hydrator) has none either.

To close this, `ConnectionManager.addUserSpace(userId, spaceId)` — the single chokepoint every join path funnels through, and which is **not** used on reconnect (that path uses `setUserSpaces`) — calls `pushSpaceVoiceState(userId, spaceId)`, which builds the same per-space snapshot via `buildSpaceVoiceState` and pushes it to the user as a `space_voice_state` event. Delivery rides the same ordered WebSocket as the `voice_state_update` deltas, so there is no snapshot-vs-stream race. The push is skipped when the user has no connection, or the space has no active voice and no restrictions (e.g. space creation). The client applies it scoped to `spaceId` (`utils/voiceStateSync.applySpaceVoiceState`): it merges occupants/statuses and rebuilds only that space's restriction keys, never disturbing voice state in other spaces.

---

## Bots

A bot authenticates like any client (`{ type: 'auth', token }`, the token is the bot's JWT) and receives the same events as any member of the same chats; the server does not filter the ordinary events (no rule by mention or by kind of chat). See [bots.md](bots.md) for what a bot author needs (self-events, mentions, reconnecting).

**Client to server, bots only:** `bot_voice_join { channelId }` and `bot_voice_leave { channelId }` seat a bot in a space voice channel and take it out again without touching its other seats (up to 25); the room is told with the ordinary `voice_state_update`. See [bots.md](bots.md), section 5c.

**Server to a bot:** `interaction_created { interaction: { id, command, subcommand?, options, resolved?, user, channelId?, spaceId?, dmChannelId?, expiresAt } }` when a person invokes one of the bot's slash commands; only the invoked bot's sockets receive it. See [bots.md](bots.md), section 5b.

**Server to the invoker of a slash command:** `interaction_ephemeral { reply: { id, interactionId, command, user, content, createdAt, channelId?, spaceId?, dmChannelId? } }` when the bot answers with `ephemeral: true`; only the invoker's sockets on this instance receive it, nothing is stored, and the client shows it in that chat until a reload or a dismiss. See [bots.md](bots.md), "Answering".
