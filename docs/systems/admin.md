# Administration

What the admins of an instance decide and do: instance settings, accounts, registration invites,
storage, the update check and backups. Configuration of the installation itself (environment,
containers, restore) is in [deployment.md](deployment.md). All routes are listed in [api.md](api.md).

## Who is an admin

- The first account that signs up is an admin. Registration has to be open for it: with
  `REGISTRATION_OPEN=false` a new instance asks for an invite that nobody can make yet.
- Admins make others admins. It is a flag on the account, not a role; bots can have it.
- An admin holds every permission in every space ([permissions.md](permissions.md)) and can create
  spaces while space creation is closed.
- Admin routes refuse everybody else with `403 forbidden`.
- The last person who is an admin cannot be demoted (`last_admin_cannot_be_demoted`). Admin bots do
  not count, because they cannot open the settings. Whoever takes the flag away has to still be an
  admin when the change is written.

## Instance settings

| Route | Who |
|---|---|
| `GET /api/instance/info`, `GET /api/instance/terms` | anybody |
| `GET`, `PATCH /api/settings/instance` | admins |
| `GET /api/settings/streaming` | anybody signed in |
| `PATCH /api/settings/streaming` | admins |

A `PATCH` changes what it names and answers the whole document. It is checked and stored in one
write, so two admins do not undo each other's fields. `null` for a number or switch changes nothing.
A value of the wrong type is `validation_failed`.

`GET /api/instance/info` answers `name`, `version`, `protocol`, `commit` (or `null`),
`sourceCodeUrl`, `registrationOpen`, `spaceCreationOpen`, `maxStickerSizeMb` and `termsRevision`. `sourceCodeUrl` and `commit` are the
source offer that AGPL-3.0 section 13 asks for: whoever runs changed code has to point
`VEYVOX_SOURCE_URL` at it. The sign-in screen shows them, and **Terms and privacy** in the settings.

`protocol` is a number for clients that are installed and can be older or newer than the server
(`PROTOCOL` in `crates/protocol`). It grows only when a client has to do something differently. A new
field or event does not change it, because whoever does not know them ignores them. Servers up to
1.19.0-beta-2 do not say it, which means 0.

### General

| Field | Rule | Default | Refusal |
|---|---|---|---|
| `instanceName` | 1-32 characters, trimmed | `Veyvox` | `instance_name_length` |
| `registrationOpen` | switch | `REGISTRATION_OPEN`, else on | |
| `spaceCreationOpen` | switch | on | |
| `gifApiKey`, `giphyApiKey` | text; empty or `null` removes it | none | |
| `termsOfUse`, `privacyPolicy` | up to 100000 characters, trimmed; empty or `null` removes it | none | `terms_too_long` |
| `maxUploadSizeMb` | whole, 1-8589934591 | `MAX_UPLOAD_SIZE` (100 MiB) | `upload_limit_out_of_range` |
| `maxStickerSizeMb` | whole, 1-8589934591 | `MAX_STICKER_SIZE` (5 MiB) | `sticker_limit_out_of_range` |
| `diskCleanupEnabled` | switch | off | |
| `diskCleanupThresholdPercent` | whole, 50-99 | 90 | `disk_cleanup_threshold_out_of_range` |
| `diskCleanupTargetPercent` | whole, 10 to threshold minus 5 | 80 | `disk_cleanup_target_out_of_range` |
| `diskCleanupMinAgeDays` | whole, 1-3650 | 30 | `disk_cleanup_age_out_of_range` |

- Once an admin has set registration or a size limit, the environment variable no longer counts.
- Keys are answered as `****` plus their last four characters, with `gifEnabled` and `giphyEnabled`
  beside them. A value that starts with `****` is ignored, so a client can send back what it got.
  The Klipy key (`gifApiKey`) never leaves the server otherwise. The GIPHY key does: GIPHY only
  allows calls from clients, so every signed-in member receives it (`GET /api/gif/enabled`).
- Threshold and target are checked together. Lowering only the threshold below target plus 5 is
  refused.
- `termsOfUse` and `privacyPolicy` are what the server asks of people besides the terms of Veyvox. Every
  change of a text raises the revision by one, also when it returns to an older text, and everybody is
  asked again the next time they come in ([auth.md](auth.md#terms)). `termsRevision` is 0 while both are
  empty.
- A change of `spaceCreationOpen` sends `instance_settings_updated` to everybody.

### Streaming and camera limits

The server stores these and clients keep to them when they send a picture
([voice.md](voice.md)). Possible resolutions are 540, 720, 1080, 1440 and 2160; framerates 30, 45,
60, 75, 90 and 120. Lists come back sorted, each value once.

| Field | Rule | Default |
|---|---|---|
| `maxBitrateKbps` | 500-1000000 | 20000 |
| `minBitrateKbps` | 100-1000000, below the maximum | 500 |
| `bitrateStepKbps` | 50-5000 | 500 |
| `allowedResolutions` | not empty; resolutions and `"native"` (listed last) | 540, 720, 1080 |
| `allowedFramerates` | not empty | 30, 45, 60 |
| `maxResolution` | one of the resolutions | 1080 |
| `maxFramerate` | one of the framerates | 60 |
| `bitrateMatrixOverrides` | object `"1080_60": kbps` (above 0, up to 1000000); `null` or `{}` clears | `null` |
| `allowCustomBitrate` | switch | on |

`camera` is an object of its own and can be changed in part:

| Field | Rule | Default |
|---|---|---|
| `mode` | `fixed` or `user-choice` | `fixed` |
| `allowedResolutions` | not empty | 540, 720, 1080 |
| `allowedFramerates` | not empty | 30, 60 |
| `minBitrateKbps`, `maxBitrateKbps` | 100-1000000, minimum below maximum | 300, 4000 |
| `defaultResolution`, `defaultFramerate` | among the allowed | 720, 30 |
| `defaultBitrateKbps` | between minimum and maximum | 2000 |
| `allowCustomBitrate` | switch | on |

Refusals are `streaming_*` and `camera_*` codes, with `min`/`max`, `allowed` or `invalid` in
`details`.

## Accounts

| Route | Does |
|---|---|
| `GET /api/admin/users` | one page of accounts: `{users, total, page, pageSize}` |
| `PATCH /api/admin/users/{id}/role` | `{isAdmin}` |
| `POST /api/admin/users/{id}/reset-password` | answers `{temporaryPassword}` |
| `DELETE /api/admin/users/{id}` | deletes the account |

Query of the list (what makes no sense counts as not said):

| Parameter | Meaning |
|---|---|
| `q` | part of the username or display name |
| `page`, `pageSize` | from 1; 50 by default, at most 100 |
| `role` | `admin`, `non-admin` or `bot` |
| `showDeleted=true` | also deleted accounts, shown as `Deleted User` |
| `joinedAfter`, `joinedBefore` | dates; both days included |
| `sort` | `oldest`, `az`, `za`; otherwise newest first |

- **Role.** `user_not_found`, `deleted_user_role_change`. The person gets `user_updated` and, for
  each of their spaces, `space_access_changed`; voice permissions are checked again. Nobody else is
  told.
- **Password reset.** The answer is the only time the password can be read. All sessions of the
  account end and its push subscriptions are deleted. `deleted_user_password_reset`.
- **Delete.** Refused with `admin_cannot_delete_self`, `user_already_deleted`, or
  `user_owns_spaces` with `details.ownedSpaces` (`id`, `name`). What goes with an account is the
  same as when somebody deletes their own ([auth.md](auth.md)).

## Registration invites

While registration is closed, a new account needs an invite link
(`<public origin>/register?invite=<token>`; see [auth.md](auth.md) for signing up). The public
origin is `PUBLIC_ORIGIN`, else `https://<DOMAIN>`, else `http://localhost:<port>`.

| Route (under `/api/admin/invites`) | Does |
|---|---|
| `GET ?status=active` or `archived` | `{invites}`, newest first; archived is all not active |
| `POST` | `{name, maxUses?, expiresAt?}`; answers 201 with the invite |
| `PATCH /{id}` | `name`, `maxUses`, `expiresAt`; `null` means no limit |
| `POST /{id}/revoke` | answers `{invite}` |
| `POST /{id}/reinstate` | `maxUses?`, `expiresAt?`; answers `{invite, tokenRotated}` |
| `DELETE /{id}` | deletes the invite and its redemptions, not the accounts |
| `GET /{id}/redemptions` | `{redemptions}`, last first |

An invite has `id`, `token`, `name`, `status`, `maxUses`, `usedCount`, `expiresAt`, `revokedAt`,
`createdBy`, `createdByUsername`, `createdAt`, `lastRedeemedAt` and `url`. A redemption has `id`,
`userId`, `registrantUsername` (the name at sign-up), `currentUsername`, `isDeleted`, `redeemedAt`.

- `status` is derived, never stored: `revoked`, else `expired`, else `exhausted`, else `active`.
- Names are 1-64 characters (`invite_name_length`). `maxUses` is at least 1 and at least the uses
  so far (`invite_uses_too_few`). A new invite cannot expire in the past (`invite_expiry_past`); a
  change may, which ends it.
- A revoked invite cannot be changed or revoked again (`invite_revoked`).
- Reinstating a revoked invite gives it a new token, so the withdrawn link stays dead. An expired
  or used-up one keeps its link. It must be active afterwards (`invite_still_unusable`); an active
  one is `invite_active`.
- Invites stay when their creator's account is deleted.
- Clients use `url` as it is; they do not build it.

## Storage

Admin routes under `/api/admin/storage`. What counts as unused, the janitor and the disk cleanup are
in [uploads.md](uploads.md).

| Route | Does |
|---|---|
| `GET /stats` | totals: referenced, orphaned, unsent and unfinished uploads, `breakdown` by type |
| `GET /orphans` | `{orphans: [{filename, size, modifiedAt}]}`, largest first |
| `POST /cleanup` | `{dryRun?}`: unused files and unsent uploads older than an hour |
| `POST /cleanup-media` | `{maxAgeDays, dryRun?}`: files of older messages; the messages stay |
| `POST /cleanup-tus` | `{maxAgeHours? = 1, dryRun?}`: unfinished uploads |
| `GET /disk` | disk usage, cleanup settings, last run |
| `POST /disk/sweep` | runs the disk check now: `{run, status}` |

- Cleanups answer `{dryRun, deletedFiles, freedBytes, deletedAttachmentRecords, errors}`, with at
  most 20 errors. Ages are whole numbers from 1 (`cleanup_age_invalid`).
- The disk cleanup is off until an admin turns it on, because it deletes what people sent. The
  server then checks every 15 minutes. `sweep` answers `disk_cleanup_disabled` while it is off, and
  `run: null` if the disk is below the threshold or another cleanup is running.

## Updates

`GET /api/admin/instance/update-status` (admins; `?refresh=true` asks again):

```
{ current: {version, commit}, latest: {version, url, publishedAt} | null,
  state: "up-to-date" | "update-available" | "unknown",
  reason: "disabled" | "unreachable" | "rate-limited" | "unparseable" | null,
  checkedAt, checkEnabled, channel: "prebuilt" | "source" | "unknown",
  automatic,
  updater: { state: "missing" | "ready" | "requested" | "running" | "done" | "failed",
             version, at,
             reason: "no-answer" | "backup" | "download" | "unhealthy" | "pinned" | "other" | null } }
```

`POST /api/admin/instance/update` (admins) lets the updater install `latest` and answers 202 with the same.
It refuses with `updater_missing`, `update_running` or `update_not_needed`.

- GitHub is asked when an admin's client asks, and every 6 hours by a server that updates itself. The
  request names neither the instance nor its version.
- A pre-release looks for the newest version of all, any other version only for releases.
- An answer is kept for 6 hours, a failure for 36 minutes. A failure is `state: "unknown"` with a
  `reason`, not an error. A version newer than the last release is `up-to-date`.
- `VEYVOX_UPDATE_CHECK=false` turns it off. `VEYVOX_INSTALL_CHANNEL` (`prebuilt` or `source`) says
  which commands the client shows.
- **The server cannot replace itself**, on purpose: that needs the Docker socket, which is root on the
  host, and this server parses files and pages that strangers send. It leaves an empty file,
  `data/update-request`, and `scripts/ops/updater.sh` on the host does the rest. That script takes nothing
  from the server and says how far it is in `updater/status.json`, which the server cannot write. See
  [deployment.md](deployment.md#the-updater) and
  [0009](../decisions/0009-updates-from-the-panel.md).
- Without that file the updater is `missing`, and the client shows the commands. A request that nobody took
  after a minute is `failed` with `no-answer`; an update that runs for 3 hours was interrupted.
- **By itself** (`autoUpdate` of `/settings/instance`, on by default): every 10 minutes the server sees
  whether there is something to install, with what it knows from the last 6 hours. While somebody is in a call
  it waits, for 24 hours at most. A version that did not work here (`unhealthy`), or that the operator does not
  want (`pinned`), is not tried again by itself; after another failure it waits 6 hours.
- The client of an admin asks with every new connection and every 6 hours after that
  (`crates/ui/src/updates.rs`), and every 3 seconds while an update runs. Other clients do not ask.

## Backups

Copies of the database, taken while the server runs. Uploaded files are not in them.

| Kind | When | Kept |
|---|---|---|
| `scheduled` | every `BACKUP_INTERVAL_HOURS` (24), the first one period after the start | `BACKUP_KEEP_SCHEDULED` (7) |
| `pre-migration` | before a new version changes the schema | `BACKUP_KEEP_PREMIGRATION` (5) |
| `manual` | `veyvox backup` | `BACKUP_KEEP_MANUAL` (10) |

- They are `veyvox-<time>-<kind>.db` in `BACKUP_DIR` (`backups/` beside the database). Copies named
  `backspace-…` by Veyvox 1.x in the same directory are counted and deleted by the same rules.
- A copy gets its name only when it is complete, checked (`quick_check`) and on the disk. The newest
  of each kind always stays, also with a keep value of 0.
- `BACKUP_DISABLED=true` stops the scheduled ones only.
- `BACKUP_OFFSITE_CMD` runs through `/bin/sh` with the path of each new copy as its last argument,
  without `JWT_SECRET` and `METRICS_TOKEN` in its environment. A failure is logged; the copy stays.
- How fresh the last copy is shows in the metrics ([diagnostics.md](diagnostics.md)).

## Where it is

| Path | What |
|---|---|
| `crates/services/src/instance/` | settings, instance info, updates |
| `crates/services/src/administration/` | accounts and invites |
| `crates/services/src/storage/` | storage numbers and cleanups |
| `crates/server/src/http/{settings,administration,storage}.rs` | the routes |
| `crates/store/src/backups.rs`, `crates/server/src/{backups,jobs}.rs` | backups and timers |
| `crates/protocol/src/admin/` | what is asked and answered |
| `crates/ui/src/windows/settings/instance/`, `crates/ui/src/updates.rs` | the panels, and the notice of an update |
