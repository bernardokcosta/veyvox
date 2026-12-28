# Permissions

What members of a space may do: the permission bits, how they add up in a channel, who may change
whose permissions, and who is told about them. The routes that change roles, members and overrides
are in [spaces.md](spaces.md).

## Rules

- The rules are pure functions in `crates/domain/src/permissions/`. The server asks them; it has no
  second version of a rule anywhere.
- Clients follow the same rules in `packages/shared/src/permissions.ts` to decide what to offer.
  They only decide what is shown. The server checks every request again.
- Somebody who is not in a space may do nothing in it. Without this, the `@everyone` role would let
  strangers read channels and make invites.
- An event about a channel reaches only members who can see that channel, and a message never
  carries text from a channel its reader may not see.

## The bits

| Bit | Name | Allows |
|---|---|---|
| 0 | `ADMINISTRATOR` | everything below, in every channel |
| 1 | `VIEW_CHANNEL` | see a channel and its messages |
| 2 | `MANAGE_CHANNELS` | create, change and delete channels and categories |
| 3 | `MANAGE_ROLES` | roles, who has them, and overrides |
| 4 | `MANAGE_SPACE` | settings, join requests, soundboard, games, bots, nicknames of others |
| 5 | `CREATE_INVITE` | get the invite code |
| 6 | `KICK_MEMBERS` | remove members |
| 7 | `BAN_MEMBERS` | ban and unban |
| 10 | `SEND_MESSAGES` | write in text channels |
| 11 | `MANAGE_MESSAGES` | delete messages of others, pin and unpin |
| 12 | `ATTACH_FILES` | send files |
| 13 | `READ_MESSAGE_HISTORY` | read older messages, search, be told unread counts |
| 14 | `ADD_REACTIONS` | react |
| 15 | `MENTION_EVERYONE` | mention `@everyone`, `@here` and every role |
| 16 | `MANAGE_WEBHOOKS` | the webhooks of a channel ([webhooks.md](webhooks.md)) |
| 20 | `CONNECT` | join a voice channel |
| 21 | `SPEAK` | microphone and camera |
| 22 | `MUTE_MEMBERS` | mute others in voice |
| 23 | `DEAFEN_MEMBERS` | deafen others in voice |
| 24 | `MOVE_MEMBERS` | move others between voice channels |
| 25 | `STREAM` | share a screen |
| 26 | `DISCONNECT_MEMBERS` | disconnect others from voice |
| 29 | `CREATE_STICKERS` | create the sticker album of the space and add to it |
| 30 | `MANAGE_STICKERS` | create the album, rename and remove what is in it |

A new space gives `@everyone`: `VIEW_CHANNEL`, `SEND_MESSAGES`, `CREATE_INVITE`, `CONNECT`, `SPEAK`,
`ATTACH_FILES`, `READ_MESSAGE_HISTORY`, `ADD_REACTIONS` and `STREAM`. The others are granted by role.

**On the wire** permissions are a decimal number in a string, because they do not fit a JavaScript
number: digits only, no sign, no spaces, no leading zero, at most 64 bits. Anything else is refused
with `permissions_invalid` (roles) or `override_bits_invalid` (overrides). Bits without a name are
kept as they are.

## What somebody may do

1. The owner of the space and the admins of the instance may do everything. Somebody who is not a
   member may do nothing.
2. In the space: the permissions of `@everyone` (the role with the id of the space) plus those of
   every role they have. With `ADMINISTRATOR` they may do everything, and overrides do not matter.
3. In a channel, overrides change that in three steps. In each step what is denied is taken away
   first, then what is allowed is added; and the category comes before the channel, so the channel
   has the last word.
   1. the override for `@everyone`
   2. the overrides for their roles, all together: if one role denies and another allows, it is
      allowed
   3. the override for this member
4. Nobody speaks in the AFK channel of a space, the owner included.

A member override is therefore stronger than any role override, and a category cannot undo what a
channel says about the same person.

**Private.** A channel or category is private when its own override for `@everyone` denies
`VIEW_CHANNEL`. Nothing else is stored for it, so the lock icon and the rule cannot disagree. Clients
get it as `isPrivate`.

**Following the category.** A channel follows its category while its own overrides say nothing that
the category's do not. A new channel has none, so it follows. The overrides of a category are never
copied to a channel: a copy would go on allowing somebody whom the category no longer allows.
`POST /channels/:id/overrides/sync` drops the channel's own.

## Who may change what

### Rank

The position of a role is its rank; `@everyone` is 0 and all others are different numbers from 1 up.
A member ranks as high as their highest role. Being too low is refused with `role_hierarchy`.

| Action | Needs |
|---|---|
| Kick, ban, change the nickname or roles of a member, moderate them in voice, write an override for them | to rank higher than them |
| Create, change, move, delete, give or take a role, write an override for it | to rank higher than the role, and than the place it moves to (a new one starts at 1) |
| Change one's own roles | to own the space (`cannot_change_own_roles`) |

- The owner and instance admins rank above everybody. Nobody acts on the owner.
- `ADMINISTRATOR` does not raise a rank. Its role counts by its position like any other.
- The roles of the owner only name and colour them, so anybody who may manage a role may give it to
  the owner or take it away.
- What rank protects is the member, not the effect: whoever may edit a low role changes it for
  everybody who has it, higher members included. A member keeps a permission for sure by having it
  from a role at their own rank.
- Leaving, moving oneself between channels and an override for oneself are not moderation. Unbanning
  needs only `BAN_MEMBERS`.

### Held permissions

Somebody who manages roles can only switch permissions that they have themselves in the space. A
permission they have through a channel override does not count.

| Change | Refusal |
|---|---|
| allow one they lack, or give somebody a role that has it | `cannot_grant_unowned_permissions` |
| deny one they lack in an override | `cannot_deny_unowned_permissions` |
| take one they lack off a role or an override, or delete a role or override that has it | `cannot_change_unowned_permissions` |

- What they lack and do not touch stays, so they can still edit the rest.
- Deleting counts as taking everything off. Otherwise deleting and creating again would get around
  the rule.
- Taking a role away from a member needs only rank.
- A new role without `permissions` gets the defaults above, as far as its creator has them.

### Two editors at once

Permissions are saved as whole values, so two people editing the same one would undo each other. A
change can name the version it started from, and is refused if the stored value is another one.

| Value | Field | Refusal |
|---|---|---|
| permissions of a role | `permissionsVersion` | `role_permissions_conflict` |
| one override | `version` (`?version=` for `DELETE`) | `overrides_conflict` |
| all overrides of a channel (`sync`) | `version`, required | `overrides_conflict` |

A version is a hash of the value: FNV-1a (64 bits, 16 hexadecimal digits) of `role:<bits>`, of
`override:<allow>:<deny>`, or of the sorted overrides. No override at all is `none`. Clients compute
the same (`rolePermissionsVersion`, `overrideVersion`, `overrideSetVersion` in `packages/shared`),
and `GET …/overrides` and `PUT …/overrides` also answer it. A value that changed and changed back has
its old version, which loses nothing. Without a version, a change replaces whatever is there.

### Roles of bots

A role with `managedBotId` belongs to one bot. Rank and held permissions apply to it as usual. It
cannot be given to anybody else, taken from its bot or deleted (`role_managed_by_bot`); it goes when
the bot leaves the space ([bots.md](bots.md)).

## Mentioning many people

| Written | Means | Without `MENTION_EVERYONE` |
|---|---|---|
| `@everyone`, `@here` | everybody who sees the channel | refused |
| `<@&roleId>` | everybody with the role | only if the role is `mentionable` |
| `<@&owner>` | the owner of the space | only if `ownerDisplay.mentionable` is on |

- `@here` does not look at who is online. What somebody is told is up to their own settings.
- Inside code these are plain text. `@everyone` and `@here` count only as words of their own: not in
  `a@everyone` or `@everyone-else`.
- The permission is checked in the channel. A message without it is refused whole
  (`missing_permission` with `details.permission`), so the client can keep the draft. An edit is
  refused only for a mention that was not there before.
- Every message of a channel carries `mentionEveryone` and `mentionRoleIds`, which the server fills
  in. Clients alert on these and never on the text. System messages mention nobody, and webhooks
  never everybody ([webhooks.md](webhooks.md)).
- Text is read by one function on each side: `crates/domain/src/mentions.rs` and
  `splitMentions` in `packages/shared/src/mentions.ts`. They have to agree.

## Answering a message

`replyToId` has to name a message in the same channel or conversation (`reply_target_invalid`). In a
channel it has to be one that a person or webhook wrote. The rule is not "one that the author can
read": the answered message travels inside the new one to everybody in the channel, who may not be
allowed to read where it came from.

## Who is told what

| Reader | Roles | Overrides | Own permissions |
|---|---|---|---|
| Not a member (invite preview) | none | refused | none |
| Member | name, colour, position, … without `permissions` | refused | `myPermissions` of the space and of each channel they see |
| Member with `MANAGE_ROLES` in the space | with `permissions` | `GET …/overrides` | the same |

- `MANAGE_ROLES` counts in the space, not through a channel override.
- The roles listed with each member never have `permissions`.
- When permissions move (a role, somebody's roles, the owner, an instance admin), clients get
  `space_access_changed` and load the space again, which then shows what they may see now. Channel
  events follow for channels that appeared or disappeared ([websocket.md](websocket.md)).
- Making somebody an instance admin is told to that person only. The member lists of others show it
  after their next refresh.
- `GET /channels/:id/viewers` answers who can see a channel (`VIEW_CHANNEL`; in voice also
  `CONNECT`), for the member list and the mention picker. Only somebody who sees the channel may ask.

## What clients must keep

- Read a permission where the server checks it: in the channel (`myPermissions` of the channel) for
  viewing, writing, files, reactions, history, managing messages and webhooks, mentions, voice, and
  changing or deleting that channel; in the space for everything else, overrides included. A control
  that reads the other one is hidden while allowed, or shown and refused.
- Voice moderation is checked in the channel the other person is in.
- Lock what the viewer does not hold instead of hiding it, and say why.
- After a version conflict, load the value again and drop the edit.
- An unknown bit is not an error. Send it back unchanged.

## Where it is

| Path | What |
|---|---|
| `crates/domain/src/permissions/` | bits, resolution, rank, held permissions, versions |
| `crates/domain/src/mentions.rs` | reading mentions |
| `crates/services/src/spaces/`, `crates/services/src/channels/` | roles, members, overrides |
| `crates/services/src/facts/` | the roles and overrides in memory that questions are answered from |
| `packages/shared/src/permissions.ts`, `packages/web/src/utils/roleHierarchy.ts` | the client side |

`crates/domain/tests/permissions_parity.rs` checks the rules against about 2,000 recorded cases
(`tests/fixtures/permissions.json`): resolution, rank, held permissions, versions and the wire form.
They were recorded from the rules of Veyvox 1.x, which decided what the roles and overrides of
existing spaces mean. A case that changes is a change of what members may do in those spaces.
