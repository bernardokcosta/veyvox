# Social

Friends, friend requests, finding people and what two accounts have in common. Conversations are
in [dm-system.md](dm-system.md).

## Rules

- People are identified by account id. A username is looked up exactly (trimmed, lowercased);
  nothing is inferred from its characters.
- Only people make friends here: a bot cannot send a request (`bots_native_only`) or receive one
  (`bots_no_friends`).
- At most one pending request exists between two people, in either direction.
- Friendship is what allows adding someone to a group and sending them a space invite
  ([dm-system.md](dm-system.md)). Opening a one-to-one conversation does not need it.

## Routes and events

| Route | What | Event to the other side |
|---|---|---|
| `GET /social/friends` | oldest first, with `addedAt` | |
| `DELETE /social/friends/:id` | `not_friends` if none | `friend_removed` |
| `GET /social/requests` | pending ones, oldest first | |
| `POST /social/requests` `{username}` | 201 `{success, requestId}` | `friend_request_received`, plus a push |
| `PATCH /social/requests/:id` `{status}` | `accepted` or `declined`, recipient only | `friend_request_accepted`, `friend_request_declined` |
| `DELETE /social/requests/:id` | cancel, sender only | `friend_request_cancelled` |

The sender's own sessions also get `friend_request_sent`. On acceptance each side gets the
other's presence, since presence otherwise arrives only on change
([activity-presence.md](activity-presence.md)).

Refusals: `username_required`, `user_not_found`, `cannot_friend_self`, `already_friends`,
`friend_request_pending`, `friend_request_not_found`, `friend_request_not_pending`,
`friend_request_not_recipient`, `friend_request_not_sender`.

## Finding people

| Route | What |
|---|---|
| `GET /social/discover?q&limit&offset` | `{users, total}`; limit 24, at most 100 |
| `GET /social/search?q` | at most 10; empty `q` finds nobody |
| `GET /users/:id/mutuals` | `{mutualFriends, mutualSpaces}` |

- Both lookups match a part of the username or display name, never the caller, deleted accounts or
  accounts with `discoverable` off. Turning it off does not stop a request by exact username.
- Discover pages by newest account and sorts each page by mutual friends. Each entry carries
  `mutualFriendCount`, `mutualSpaceCount`, `relationship` (`none`, `friends`,
  `outbound_pending`, `inbound_pending`) and `requestId` when pending.
- Discover and search share a limit of 30 a minute per account.

## Where it is

| Path | What |
|---|---|
| `crates/services/src/social/` | friends, requests, discover and search |
| `crates/services/src/accounts/mutuals.rs` | mutuals |
| `crates/server/src/http/social.rs` | routes |
