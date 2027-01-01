# Spaces

A space is a community: members, roles, text and voice channels grouped in categories, and the
ways in (invite code or join request). This file also covers each user's sidebar layout and
notification settings. The permission rules (bits, hierarchy, overrides, who receives what) are
in [permissions.md](permissions.md); route conventions in [api.md](api.md), events in
[websocket.md](websocket.md).

## Rules

- A change is all or nothing: one refused field or item leaves everything as it was.
- Who may do what is checked against the space as the write sees it, not as it was when the
  request arrived.
- A change that can move what members see or may do emits `space_access_changed` and checks
  again who may speak in voice. There are no separate role events.
- People are compared by account id. An `@` in a username means nothing. An invite link of
  another server is refused by the client, never reduced to its code, which could match a
  local space.

## Spaces

| Route | What |
|---|---|
| `GET/POST /spaces` | own spaces / create (201) |
| `GET/PATCH/DELETE /spaces/:id` | open, change, delete |
| `PATCH /spaces/:id/transfer-ownership` | `{newOwnerId}` |

**Create.** `{name, icon?, banner?, avatarColor?, visibility?, description?}`.

- Name 1-100 UTF-16 units, trimmed (`space_name_required`, `space_name_length`).
- `visibility`: `public`, `request` or `private` (default).
- `description` is trimmed and cut at 200. An unknown `avatarColor` becomes a random one.
- When the instance closes space creation, only admins may (`space_creation_disabled`).
- The space starts with `@everyone` (same id as the space), one text and one voice channel in
  two categories, and an invite code.

**Open.** Only channels the caller can see (with `myPermissions`, `isPrivate`), all categories,
members, roles (a role's permissions only for `MANAGE_ROLES`). Others get `not_space_member`.

**Change** (`MANAGE_SPACE`; `no_fields_to_update` when empty; emits `space_updated`):

| Field | Rule | Refusal |
|---|---|---|
| `name`, `description` | as above | |
| `icon`, `banner` | an unused picture uploaded by the caller | `icon_url_invalid`, `banner_url_invalid` |
| `avatarColor` | a known colour; `""` clears | `avatar_color_invalid` |
| `visibility` | the three above | `space_visibility_invalid` |
| `afkChannelId` | voice channel of this space, `null` off | `space_afk_invalid_channel` |
| `afkTimeoutSeconds` | 60, 300, 900, 1800 or 3600 | `space_afk_invalid_timeout` |
| `ownerTitle` | owner only; one line, 1-32; `null` clears | `space_owner_title_invalid` |
| `ownerDisplay` | owner only | `space_owner_display_invalid` |

A request with an owner-only field from anyone else is refused whole (`space_owner_only`).
Nobody, the owner included, may speak in the AFK channel.

### Owner display

`ownerDisplay` says how the owner appears in the member list: `hoisted`, `colorOverridesRoles`,
`crown`, `mentionable` (booleans) and `color` (`#rrggbb`, or `null` for the default). Fields left
out keep their value; an empty or unknown one is refused.

**Transfer** is for the owner (`new_owner_required`, `new_owner_not_member`, `already_owner`). It
resets the owner title and display. **Delete** is for the owner: channels, messages and files go,
and each member gets `member_left` about themself.

## Invites and joining

| Route | What |
|---|---|
| `POST /spaces/:id/invite` | the code (`CREATE_INVITE`) |
| `GET /spaces/invite/:code/preview` | name, description, icon, member count, visibility; no account needed |
| `POST /spaces/join` `{inviteCode}`, `POST /spaces/:id/join` | join |

- A space has one code of 8 hex characters. It does not expire and there is no route to replace it.
- Refusals: `invite_code_required`, `invite_not_found`, `user_banned`, `already_member`.
- `public` and `private` spaces behave alike: the code admits. A `request` space admits nobody
  by code; it answers `join_request_pending` or `join_request_required` with `details.spaceId`.
- One window makes a space or enters one (`crates/ui/src/windows/space_forms/add_space.rs`). It asks for the preview when
  somebody stopped writing for 400 ms, so they see the space before they enter. Whoever may not create spaces sees only the
  way in.

### Join requests

| Route | What |
|---|---|
| `POST /spaces/:id/request-join` `{message?}` | ask (201); message cut at 500 |
| `GET /spaces/:id/join-requests?status=` | pending by default, oldest first (`MANAGE_SPACE`) |
| `PATCH /spaces/:id/join-requests/:request` `{action}` | `accept` or `decline` (`MANAGE_SPACE`) |
| `GET /users/@me/join-requests?status=` | own requests |

Asking refuses `space_not_requestable`, `user_banned`, `already_member`, `join_request_pending`;
5 at once, then one per 12 s. Managers get `join_request_received`; the asker gets
`join_request_accepted` (with the space) or `join_request_declined`. A decided request answers
`join_request_decided`.

## Members and bans

| Route | What |
|---|---|
| `GET /spaces/:id/members` | list |
| `PATCH /spaces/:id/members/:user` `{roleIds?, nickname?}` | at least one |
| `DELETE /spaces/:id/members/:user` | leave (self) or kick (`KICK_MEMBERS`) |
| `POST /spaces/:id/members/:user/roles` `{roleId}`, `DELETE …/roles/:role` | one role |
| `GET/POST /spaces/:id/bans`, `DELETE /spaces/:id/bans/:user` | `BAN_MEMBERS` |

- Own nickname: anyone. Another's needs `MANAGE_SPACE` and rank above them, never the owner's.
  At most 32, one line, no control or bidi characters; blank clears.
- `roleIds` is the whole set (`MANAGE_ROLES`). Only the owner changes their own roles. Rank and
  held-bits rules: [permissions.md](permissions.md). A bot's managed role always stays.
- The owner cannot leave (`space_owner_cannot_leave`) or be kicked or banned.
- A person who leaves keeps their roles and member overrides for a return. A bot loses them,
  and its managed role.
- Ban `{userId, reason?}` (reason cut at 500) also works on a non-member. It takes their roles,
  removes them, declines a pending request and sends them `member_banned`.

## Roles

`POST /spaces/:id/roles` (201) and `PATCH/DELETE /spaces/:id/roles/:role`, all `MANAGE_ROLES`.

- Fields: `name` (unique ignoring ASCII case, ≤100), `color` (≤32), `permissions`,
  `mentionable`,
  `hoisted` (own group in the member list). A new role sits just above `@everyone`, with the
  default permissions the creator holds.
- Order: `PATCH {position}` (1 = just above `@everyone`) or `{above}` / `{below}` with a role id;
  an anchor wins over `position`. Positions stay gapless.
- `permissionsVersion` with `permissions` refuses a stale edit (`role_permissions_conflict`).
- `@everyone` cannot be deleted, moved, hoisted or made mentionable. A bot's managed role can be
  edited but not deleted or assigned.

## Channels and categories

| Route | What |
|---|---|
| `GET/POST /spaces/:id/channels` | list; create `{name, type, topic?, categoryId?}` (201) |
| `PATCH/DELETE /channels/:id` | `name`, `topic`, `position`, `categoryId`, `voiceBitrateKbps` |
| `POST /spaces/:id/categories`, `PATCH/DELETE /categories/:id` | `name`, `position` |
| `PATCH /spaces/:id/channel-layout` | reorder both |
| `GET /channels/:id/viewers` | who can see it (voice: who may also connect) |

- Creating and layout need `MANAGE_CHANNELS` in the space; editing a channel needs it there.
- In the apps the name of the space above its channels opens a menu with all there is to do with the
  space: make a channel or a category (one window, `windows/space_forms/add_channel.rs`), invite,
  settings, notifications, leave or hand over (`frame/channels/menus.rs`). It shows what somebody
  may do. A right click beside the channels opens the same menu, and a phone has it too.
- Channel names are lowercased with spaces turned to `-`; category names are trimmed; both 1-100.
  Topic ≤1024, never cut; blank clears. `type` is `text` or `voice`. Bitrate is 64, 128 or 256,
  voice only.
- Deleting a category keeps its channels, uncategorized. Deleting an AFK channel turns AFK off.
- `channel-layout` takes both arrays, `channels [{id, position, categoryId}]` and
  `categories [{id, position}]`; `channel_layout_updated` carries each user's visible part.

### Overrides

`GET/PUT /channels/:id/overrides` and `DELETE …/overrides/:targetType/:targetId?version=`, the
same under `/categories/:id`; `POST /channels/:id/overrides/sync {version}` drops a channel's own
overrides so it follows its category. All need `MANAGE_ROLES`. `PUT` takes
`{targetType, targetId, allow?, deny?, version?}`; a stale `version` answers
`overrides_conflict`. `SPEAK` cannot be newly allowed in the AFK channel. Rules:
[permissions.md](permissions.md).

After a change, each member gets `channel_created` for what they now see, `channel_deleted` for
what they no longer see and `channel_updated` for the rest, so a client never learns of a hidden
channel.

## Sidebar layout

`PUT /users/@me/space-layout {items: [{t: "s"|"f", id}], folders: {key: {name, color, spaceIds}},
updatedAt?}` stores the order of one's spaces and folders, and emits `space_layout_updated` to
one's own sessions. A new folder's key starts with `new:`; a folder left out of `folders` is
deleted. A write older than the stored `updatedAt` changes nothing and answers the current layout.

## Notification settings

| Route | What |
|---|---|
| `GET /users/@me/notification-settings` | `{settings}` for what one can still reach |
| `PATCH /spaces/:id/notification-settings` | the space |
| `PATCH /channels/:id/notification-settings` | one visible channel |

`{level?, mute?, suppressEveryone?, suppressRoles?}`: `level` is `all`, `mentions`, `nothing` or
`null` (inherit; the default is `mentions`); `mute` is `1h`, `8h`, `24h`, `indefinite` or `null`.
The `suppress*` fields are for spaces only. Every change emits `notification_settings_updated`
with a strictly newer `updatedAt`, also when the row ends up empty and is removed. The channel
level beats the space level; either mute mutes. The settings are not in `ready`.

## What clients must keep

- A link with a foreign origin is not previewed or joined (`crates/client/src/invite.rs`). The
  canonical link is `{origin}/join/{code}`.
- A `space_invite` card previews only when its origin is the current one and the preview's space
  id matches.
- Apply `space_layout_updated` and `ready`'s layout only if not older than what is held.
- A client and the server resolve notification levels the same way (`crates/client/src/world/alerts.rs`
  and `crates/services/src/push/alerts.rs`).

## Where it is

| Path | What |
|---|---|
| `crates/services/src/spaces/` | spaces, members, roles, invites, requests, bans, sidebar layout |
| `crates/services/src/channels/` | channels, categories, overrides, visibility |
| `crates/services/src/notification_settings.rs` | notification settings |
| `crates/server/src/http/{spaces,space_members,channels,notification_settings}.rs` | routes |
| `crates/domain/` | the permission rules |
