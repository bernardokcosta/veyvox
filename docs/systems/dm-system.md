# Direct messages

Conversations outside spaces: between two people, or in a group of up to 10. This file also covers
pinned messages (in channels too), system messages and space invites. Events are listed in
[websocket.md](websocket.md), routes in [api.md](api.md).

## Rules

- Only members can read or write a conversation (`not_dm_member`, `dm_not_found`).
- There is one conversation per pair of accounts, whoever starts it. Why it is keyed that way:
  [decision 0002](../decisions/0002-dm-conversation-identity.md). The key never leaves the server.
- A conversation is not shown to the other person until a message arrives.
- A pair whose other account is deleted can still be read, but not written to
  (`recipient_deleted`).
- The server writes system messages. They cannot be edited.

## Conversations

| Route | What |
|---|---|
| `GET /dm` | open conversations, newest message first |
| `POST /dm` `{userId}` | open a pair: 201 new, 200 existing (`cannot_dm_self`) |
| `DELETE /dm/:id` | hide it for oneself; the next message brings it back |
| `GET/POST /dm/:id/messages`, `PATCH/DELETE /dm/messages/:id` | history, send, edit, delete |

Messages take text up to 4000 and attachments; sending shares one rate limit with channel
messages (12 at once, then 2 a second). Only the author edits or deletes.

## Groups

| Route | What | Who |
|---|---|---|
| `POST /dm/group` `{users: [{id}], fromDmChannelId?}` | create, at least 2 others | anyone |
| `POST /dm/:id/members` `{userId}` | add | any member |
| `DELETE /dm/:id/members` | leave | oneself |
| `DELETE /dm/:id/members/:user` | kick | owner |
| `POST /dm/:id/transfer` `{newOwnerId}` | hand over | owner |
| `PATCH /dm/:id` `{name?, icon?}` | name (1-50, `null` clears) and picture (≤8 MB image) | owner |

- Whoever is added must be a friend or one's own bot (`not_a_friend`). When a group grows out of
  a conversation the caller is in (`fromDmChannelId`), its members are exempt.
- Refusals: `group_dm_too_few_members`, `group_dm_too_many_members`, `duplicate_users`,
  `group_dm_includes_self`, `users_not_found`, `already_member`, `dm_not_group`,
  `dm_owner_only`, `owner_cannot_kick_self`, `target_not_dm_member`.
- When the owner leaves, the earliest member takes over. A group left empty is deleted after a day.
- Events: `dm_channel_created`, `dm_member_added`, `dm_member_removed`, `dm_owner_updated`,
  `dm_channel_updated`, and `dm_channel_closed` to whoever is out.

## System messages

A message of type `system` whose content is JSON with an `event`:

| `event` | Fields |
|---|---|
| `member_added` | `targetUserId`, `targetDisplayName` |
| `member_removed` | the same, `reason`: `leave` or `kick` |
| `owner_changed` | `newOwnerId`, `newOwnerDisplayName` |
| `name_changed` | `oldName`, `newName` |
| `icon_changed` | |
| `space_invite` | `spaceId`, `spaceInstanceOrigin`, `inviteCode`, `snapshot` |
| `call_history` | `startedAt`, `connectedAt`, `endedAt`, `status` ([voice.md](voice.md)) |
| `message_pinned` | `messageId` |
| `channel_poke` (channels only) | `targetUserId`, `targetDisplayName` |

The JSON shapes are `SystemEvent` in `crates/protocol/src/system.rs`, for the server and the clients.

## Space invites

`POST /dm/space-invite {target: {userId}, spaceId, inviteCode, spaceInstanceOrigin?}` sends a
`space_invite` card to a friend and answers `{dmChannelId, messageId, message}`. The code must be
that space's and the origin, if given, this server's (`invite_invalid`); also `cannot_invite_self`,
`not_a_friend`. 30 a minute. The snapshot (name, icon, colour, member count, description, instance
name) is taken when sent. Joining is the ordinary join ([spaces.md](spaces.md)).

## Conversations in the sidebar

`PUT /users/@me/sidebar-dms {dmChannelIds}` keeps up to 50 conversations in the space sidebar, in
order. Ids one is not a member of are dropped. `ready.sidebarDms` and `sidebar_dms_updated` carry
the list.

## Pins

Text channels and conversations have them: `GET/POST /channels/:id/pins`,
`POST …/pins/ack {seenAt}`, `DELETE …/pins/:messageId`, and the same under `/dm/:id`.

| | Channel | Conversation |
|---|---|---|
| Read | see it and read its history | member |
| Pin | `MANAGE_MESSAGES` | any member |
| Unpin | own pin, or `MANAGE_MESSAGES` | any member |

- `POST {messageId}` answers 201 `{pin}`, or 200 for one already pinned. At most 50
  (`pin_limit_reached`); system messages cannot be pinned; 10 at once, then one per 2 s.
- Listing gives the oldest pin first and `seenAt`, which `ack` only moves forward and never into
  the future (`pins_ack` to one's own sessions).
- A pin writes a `message_pinned` system message and emits `message_pinned`; unpinning emits
  `message_unpinned`. A pin goes when its message does.
- In a conversation the notice is passive: not unread, not the preview, does not move the
  conversation up and does not reopen a hidden one.

## What clients must keep

- A system message is data: render it from its fields and ignore an unknown `event`.
- A `space_invite` card follows the invite rules in [spaces.md](spaces.md).
- A conversation may be unknown to the client when an event about it arrives, if it is hidden.

## Where it is

| Path | What |
|---|---|
| `crates/services/src/dms/` | opening, groups, members, messages, invites, sidebar, system messages |
| `crates/services/src/pins.rs` | pins |
| `crates/server/src/http/{dms,pins}.rs` | routes |
