# Accounts and sign-in

Signing up, signing in, what proves who somebody is, passwords, one's own profile, and deleting an
account. Registration invites and what admins do to accounts are in [admin.md](admin.md), bots in
[bots.md](bots.md).

## Rules

- An account belongs to this server and is identified by its id. Names are for people: nothing is
  concluded from one, not even from an `@` in it. Older accounts can have such names and keep them.
- Credentials are checked here and never sent anywhere.
- A new password ends everything that the old one started: sessions, connections, calls and push
  subscriptions.
- Nothing sent with a sign-up gives rights. Only the first account of an instance becomes an admin by
  itself.
- What proves an identity is stored so that it cannot be used if the database is stolen: passwords as
  bcrypt hashes, bot tokens as SHA-256 hashes.

## Routes

| Route | Body | Answer |
|---|---|---|
| `POST /auth/register` | `{username, password, acceptedTerms, displayName?, avatarColor?, inviteToken?}` | 201 `{token, user}` |
| `POST /auth/login` | `{username, password}` | `{token, user}` |
| `GET /auth/check-username?username=` | | `{available, reason?, code?, details?}` |
| `GET /auth/check-invite?token=` | | `{valid: true, name}` or `{valid: false, reason}` |
| `GET /users/@me` | | own account |
| `PATCH /users/@me` | see [Profile](#profile) | own account |
| `POST /users/@me/verify-password` | `{password}` | `{valid}` |
| `PUT /users/@me/terms` | `{veyvox, server}` | `{success}` |
| `POST /users/@me/change-password` | `{currentPassword, newPassword}` | `{token}`, the new session |
| `DELETE /users/@me` | `{username, password}` | `{success}` |
| `GET /users/:id` | | an account as others see it |

## Signing up

- `username`: trimmed and lowercased, then 3-32 characters of `a-z`, `0-9` and `_`
  (`username_length_invalid`, `username_characters_invalid`, `username_taken`).
- `password`: at least 8 characters (`password_too_short`). An unknown `avatarColor` becomes a random
  one.
- Whether anybody may sign up is a setting of the instance; until an admin sets it,
  `REGISTRATION_OPEN` counts. While it is open, an invite token is ignored and not used up.
- While it is closed, an invite is needed (`invite_required`, `invite_invalid`). It is checked before
  the slow hashing, and again in the write that creates the account and counts the use. A sign-up that
  fails never uses up an invite.
- `check-invite` tells `expired` and `exhausted` apart, but calls a withdrawn, malformed or unknown
  token `invalid`, so nobody can find out which tokens existed. `check-username` answers
  `registration_closed` while registration is closed.
- Signing up or in does not make anybody appear online. Only a connection does.

## Terms

Everybody accepts the terms of Veyvox and those of the server, if it has any, before they use it. Why it is
done this way is in [0007](../decisions/0007-terms.md).

- `{veyvox, server}` names what somebody accepted: the version of the terms of Veyvox (`VEYVOX_TERMS` in
  `crates/protocol/src/terms.rs`) and the revision of those of the server, 0 if it has none.
- `acceptedTerms` is needed to sign up. Without the terms of Veyvox it is `terms_not_accepted` (403), and
  with another revision than the server has now `terms_changed` (409). An invite is checked first.
- Signing in works without, for bots, scripts and older clients. `ready.terms` says what the account
  accepted and what there is, and the client asks before it shows anything else.
- Only the last acceptance is kept, with its time, in `accepted_terms`.
- The box about the age is a statement. Nothing else checks it.
- After an important change of the texts in `crates/locale/texts/*/legal.json`, raise `VEYVOX_TERMS`, set
  `CHANGED_MS` in `crates/ui/src/terms/documents.rs`, and run `pnpm terms`.

## Signing in

- A wrong name and a wrong password are the same refusal, `invalid_credentials`.
- Sign-ins are limited per address, and per address and name together
  ([api.md](api.md#limits)). A sign-in that works gives its attempt back, so people behind one
  address do not lock each other out.
- Hashing is slow on purpose (bcrypt, cost 12), so only half of the processors do it at once. A flood
  of attempts does not slow down everything else.
- If the password changes while it is being checked, no session is given.

## Sessions

A session is a JSON Web Token signed with HMAC-SHA256 and `JWT_SECRET` (at least 32 characters, or
the server does not start). It holds `userId`, `username`, `iat` and `exp`, and ends after
`JWT_EXPIRES_IN` (30 days). No other algorithm is accepted.

- A session is refused if the account is gone (`account_deleted`) or if it was issued before the last
  change of the password (`unauthorized`). Nothing about sessions is stored, so one session alone
  cannot be ended.
- `iat` has fractions of a second. With whole seconds, a session from the same second as the change
  would be ambiguous ([decision 0003](../decisions/0003-native-session-revocation-precision.md)). The
  time of a change always moves forward, whatever the clock says.
- Changing `JWT_SECRET` signs everybody out who has a session. Bot tokens go on.
- Metrics, webhooks and file names have their own ways of access; a session is no use there.

**Bot tokens** are `bsb_<id>.<secret>`: 16 hexadecimal characters and 256 random bits. The secret is
shown once. Several can exist, and each can be withdrawn alone. A bot from Veyvox 1.x that still uses
a session token can go on until its first bot token is made ([bots.md](bots.md)).

## Passwords

- `current_password_incorrect` if the current one is wrong. Checking a password (also
  `verify-password` and deleting the account) allows 10 at once, then one per 12 s for each account.
- The answer to a change is a new session for whoever made it. All others get the close reason
  `signed out` and have to sign in again.
- There is no recovery by mail. An admin can set a temporary password ([admin.md](admin.md)).

## Profile

`PATCH /users/@me` changes what it names; `null` or blank text clears it.

| Field | Rule | Refusal |
|---|---|---|
| `displayName` | up to 32 characters | `display_name_too_long` |
| `bio` | up to 190 | `bio_too_long` |
| `customStatus` | up to 128 | `custom_status_too_long` |
| `accentColor` | `#rrggbb` | `accent_color_invalid` |
| `avatarColor` | one of the known colours | `avatar_color_invalid` |
| `avatar`, `banner` | an unused picture of one's own ([uploads.md](uploads.md)) | `avatar_url_invalid`, `banner_url_invalid` |
| `status` | `online`, `idle`, `dnd` ([activity-presence.md](activity-presence.md)) | |
| `discoverable` | can be found by others ([social.md](social.md)) | |
| `showActivity` | others see what one plays | |
| `directConnections` | other players may be connected to this person directly ([games-platform.md](games-platform.md#direct-connections)) | |
| `errorReports` | the clients tell the server what goes wrong ([diagnostics.md](diagnostics.md#client-reports)) | |
| `developerMode` | the client shows bot settings | |

- Nothing to change is `no_fields_to_update`. The profile of a bot is changed by its owner
  (`bot_profile_owner_only`).
- `user_updated` goes to everybody who knows the account. The last four settings are only in one's own
  copy. A server that does not send `directConnections` or `errorReports` has no such choice; both count as on.

## Deleting an account

- It takes the exact name and the password (`username_confirmation_mismatch`,
  `account_deletion_password_incorrect`). Somebody who owns spaces has to give them away or delete
  them first: `account_deletion_blocked_owned_spaces` with `details.ownedSpaces`.
- What goes: messages, files, reactions, memberships, friends, settings, private stickers, tokens, and
  the bots the account owns.
- What stays: the row of the account with nothing in it, so that what others wrote still has somebody
  it was for. Clients show `Deleted User`. Its id is never used again and its name becomes free.
- A conversation of two stays readable for the other person. A group goes on, with a new owner if it
  was theirs. Bans and moderation they decided stay, without their name.

## What clients must keep

- One server, one account and one connection at a time. Changing the server ends the session, the call
  and the connection, and clears everything held for the account before the first request to the new
  one. A token, a password or a cached answer never goes to another server, also when both have
  accounts with the same id.
- Only `401` from the server ends a session. After a limit, a network fault or a server error the
  session stays and the client offers to try again.
- Refresh the held token from the answer of `change-password`.
- An answer that belongs to an ended session is dropped. A late `401` must not sign out whoever signed
  in after it.

## Where it is

| Path | What |
|---|---|
| `crates/services/src/accounts/terms.rs`, `crates/ui/src/terms/` | the terms, and where people accept them |
| `crates/services/src/accounts/tokens.rs` | sessions, bot tokens, `authenticate` |
| `crates/services/src/accounts/` | signing up and in, invites, passwords, profile, deletion |
| `crates/server/src/http/{auth,users}.rs` | routes |
| `crates/server/src/http/caller.rs` | reads `Authorization` for all other routes |
| `crates/client/src/session.rs` | the session in the clients |
| `crates/desktop/src/keychain/`, `crates/android/src/secrets.rs`, `crates/web/src/browser/storage.rs` | where it is kept: the keychain of the system, encrypted on the phone, `localStorage` of the browser |
