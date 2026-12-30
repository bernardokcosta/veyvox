# Files, pictures, stickers and game icons

How files get onto an instance, what the server does with them, how they are served and when they
are deleted. Soundboard clips are in [soundboard.md](soundboard.md), shared conventions in
[api.md](api.md).

## Rules people rely on

- A file is made visible only when it is whole. A broken connection costs only the part on its way,
  and an upload goes on after a server restart.
- Names on disk are made by the server: `<id>` plus the ending of the sent name (1 to 16 ASCII
  letters or digits, lowercased). The sent name is only text: last part of the path, no control
  characters, at most 255 characters.
- The type follows from the ending, never from what the client says.
- Uploaded files are public to whoever has the address, and can never run as a page.
- A photo (JPEG) loses its position, time and device data before it is stored.
- A file that something still shows is never deleted.

## Settings

| Setting | Default | Note |
|---|---|---|
| `UPLOAD_DIR` | `<data>/uploads` | |
| `MAX_UPLOAD_SIZE` | 100 MiB, in bytes | An admin's value in MB (instance settings) wins |
| `MAX_STICKER_SIZE` | 5 MiB, in bytes | The same |
| `TUS_EXPIRATION_HOURS` | 24 | Counted from the start of an upload, not from the last part |

Files are directly in `UPLOAD_DIR`. Unfinished uploads are in `.tus/`, stickers in `stickers/`, game
icons in `game-icons/`. A backup of the files has to take all of them.

## Uploading (tus)

[tus 1.0.0](https://tus.io/protocols/resumable-upload) with `creation`, `creation-with-upload`,
`expiration` and `termination`. Every request needs sign-in and `Tus-Resumable: 1.0.0`, else `412`
with `Tus-Version`.

| Route | Answer |
|---|---|
| `POST /api/files` (or `/files/`) | `201`, `Location: /api/files/<id>`, `Upload-Expires`. Needs `Upload-Length` and `Upload-Metadata` with `originalName` or `filename`. May carry the first part |
| `HEAD /api/files/:id` | `Upload-Offset`, `Upload-Length`, `Upload-Metadata`, `Upload-Expires` |
| `PATCH /api/files/:id` | `Content-Type: application/offset+octet-stream`, `Upload-Offset`. `204` with the new offset; the last part is answered `200` with the `Attachment` |
| `DELETE /api/files/:id` | `204` |

`Attachment`: `id, messageId, filename, originalName, mimetype, size, thumbnailFilename, width,
height, duration, playable, createdAt`. `size` is that of the stored file, which is smaller than
announced when metadata was removed.

| Refusal | When |
|---|---|
| `400 validation_failed` | No name, bad number header, wrong part type |
| `403 forbidden` | Somebody else's upload |
| `404 file_not_found` | Unknown or expired. Also a `HEAD` on one whose bytes all arrived but which was never finished: send it again |
| `409 upload_conflict` | Wrong offset, or another request works on it |
| `413 file_too_large` | Larger than the limit, or more bytes than announced |
| `429 rate_limited` | 30 new uploads or 1,000 parts a minute per account |

- One part at a time per upload. A second `PATCH` makes the first end and keeps what arrived,
  because a client that lost its connection comes back before the server notices.
- A part goes on when the sender hangs up, and ends after 60 s without bytes.
- These routes have their own budgets, so a large file does not use up the account's message budget.
- `Location` is relative on purpose: the server never builds an upload address from request headers.
- If finishing fails, nothing of the upload stays.

A message names uploads in `attachments`. Each must be unsent (`attachment_invalid`) and the
sender's own (`attachment_not_owned`); in channels this needs `ATTACH_FILES`.

## Media processing

It happens before the last answer. Nothing that fails here stops the upload.

| Kind | What is done |
|---|---|
| JPEG (up to 64 MiB) | Lossless removal of EXIF, XMP, IPTC, comments and everything after the picture (gain maps, motion video). Decoding tables, JFIF, colour profile, Adobe transform and the orientation tag stay. A broken file stays as it is |
| Pictures | `width` and `height` as displayed (EXIF orientation applied). Wider than 800 px and not moving: `<id>_thumb.webp`, 800 px wide, quality 80 |
| Video | With ffmpeg: duration, size, a poster frame as thumbnail, `playable` |
| Audio | With ffmpeg: duration |

- PNG, WebP and videos keep their metadata. SVG and BMP get no size. AVIF gets size and thumbnail
  only with ffmpeg.
- `playable`: `false` for codecs browsers do not play (HEVC, ProRes, WMV, MPEG-1/2 and similar),
  `true` for H.264, VP8, VP9, AV1 and Theora in MP4, WebM or Ogg, else `null` (the client tries).
- ffmpeg and ffprobe are optional, found at run time (looked for again after 30 s), run without a
  shell, for at most 10 s, and may only open real media formats from files: a playlist that names
  other files or addresses is not followed.
- A picture over 256 MiB unpacked is not decoded. Two pictures and two videos are worked on at once.
- WebP is written by our own code (`images/webp.rs`): the Rust encoder draws green edges when a side
  is no multiple of 16, so it is given whole blocks.

## Profile pictures

Avatars, banners, space and group icons and webhook avatars are ordinary uploads that are then
claimed by the matching route. A new local file must be the caller's own unsent upload and not
already somebody's picture; an `http(s)` address without credentials is kept as it is. The
attachment row is removed, the replaced file is deleted if nothing else shows it, and the file is
made smaller in place afterwards (avatar and icon 256 px wide, banner 1280 px; GIFs keep moving,
other moving pictures stay as they are).

## Serving

`GET /api/uploads/:filename`, no sign-in, `HEAD` and `Range` work.

- `Cache-Control: public, max-age=31536000, immutable`.
- `Content-Security-Policy: default-src 'none'; style-src 'unsafe-inline'; img-src 'self'`,
  `nosniff`, `X-Frame-Options: DENY`. A file's own policy replaces the app's.
- Only pictures (not SVG), video and audio are shown. Everything else is `Content-Disposition:
  attachment` with the original name.
- File answers are not compressed, so ranges work. Missing: `404 file_not_found`.

The sticker and game icon asset routes send the same headers.

## Cleaning up

Deleting a message, a space, an account or replacing a picture deletes its files at once, if nothing
else shows them. "Shows" means attachments and their thumbnails, bookmark copies, soundboard clips,
and every avatar, banner and icon. The rest is done by jobs, which also run at start:

| Every | What |
|---|---|
| Hour | Unfinished uploads past their lifetime |
| Day | Attachments never sent (1 h grace), files nothing shows, unused sticker and game icon assets |
| 15 min | Disk pressure, if turned on |

- A file changed within the last hour stays: its row may be about to be written.
- One cleanup runs at a time. A report lists at most 20 errors.

Admins can run the steps by hand (routes and answers: [admin.md](admin.md)), with a dry run that only
counts:

- **Old media** deletes files of messages older than `maxAgeDays`. Messages stay, as do files that
  are a picture or that a newer message or a bookmark shows too.
- **Unfinished uploads** deletes those idle for `maxAgeHours` (default 1).
- Both ages are whole numbers from 1, else `cleanup_age_invalid`.

**Disk pressure** is off by default, because it deletes what people sent. When the disk of the data
directory reaches the threshold (default 90 %, 50 to 99), it first removes what nobody sees and
uploads idle for an hour. Only if that is not enough it deletes the oldest message files, never
newer than the minimum age (default 30 days, at least 1), until the target (default 80 %, at least
5 points under the threshold) or 20,000 files. A manual sweep while off is `disk_cleanup_disabled`.

## Stickers

A sticker is not an attachment. It is text: the whole content of a message, or the whole emoji of a
reaction, is `sticker:<origin>/api/stickers/assets/<sha256>.webp`. `<origin>` is `PUBLIC_ORIGIN`,
else `https://DOMAIN`, else localhost. Old tokens keep their origin when the address changes.

**Pictures.** `{name, image}` as JSON, the image in base64 (the sign-in is checked before the body is
read). PNG, JPEG, WebP or GIF, at most the sticker size before and after conversion, at most
64 megapixels over all frames. Drawn again as WebP within 512 x 512, keeping animation, plus a
128 px preview. Nothing else of the source survives. Stored once under the hash of the result.

Refusals: `validation_failed` (no base64), `file_too_large`, `sticker_invalid_image`,
`sticker_pixel_limit_exceeded`, `sticker_name_invalid` (1 to 100 UTF-16 units, one line, something
visible, no control or direction characters), `rate_limited` (30 sticker uploads a minute per
account, over all routes below).

**Serving.** `GET /api/stickers/assets/:sha256.webp` is public; `?preview` or `?thumb` give the small
one. `404 sticker_not_found`.

**Own collection**, at most 200 (`sticker_collection_full`). No events: clients read it again.

| Route | Note |
|---|---|
| `GET /api/stickers` | `{id, name, token}`, newest first |
| `POST /api/stickers` | Upload and keep |
| `POST /api/stickers/:id/collect` | `{token, name}`. Only this instance's exact token (`sticker_not_local`). One already kept is returned unchanged |
| `PATCH /api/stickers/:id` | `{name}`, only the caller's entry |
| `DELETE /api/stickers/:id` | Removes the entry, not the picture |

The server never fetches a sticker from an address a client names. To save one of another instance,
the client downloads it (without cookies) and uploads it.

### Packs

| Kind | Who sees it | Holds | Who changes it |
|---|---|---|---|
| Private | Its maker | 30 | Its maker |
| Space (one per space) | Members | 50 | Add with `CREATE_STICKERS`, rename and remove with `MANAGE_STICKERS` |
| Store | Everybody, once approved | 100 | Its maker; admins review |

A full pack is `sticker_pack_limit_exceeded`, a missing one `sticker_pack_not_found`, a long
description (over 500) `validation_failed`.

Library (private and space packs):

- `GET /api/sticker-library`: `{privatePacks, spaces[], favorites}`.
- `POST /api/spaces/:id/sticker-pack`: the space's pack, made if missing (`201`, else `200`).
- `POST /api/private-sticker-packs` `{name, description?}`; `PATCH` and `DELETE` `.../:id`;
  `POST .../:id/items/from-favorite` `{favoriteId, name?}`.
- `POST /api/sticker-library/packs/:id/items` `{name, image}`; `PATCH` and `DELETE` `.../:itemId`.

Store:

- `GET /api/sticker-store/packs?q=` and `/:id` (sign-in optional); `POST` and `DELETE`
  `/:id/install`; `GET /api/sticker-store/my-packs`.
- `POST /api/sticker-packs` `{name, description?, coverAssetId?}`; `GET /api/sticker-packs/created`;
  `GET`, `PATCH`, `DELETE /api/sticker-packs/:id`.
- `POST .../:id/items`; `DELETE .../:id/items/:itemId`; `PUT .../:id/items/order` `{itemIds}` (every
  item once); `POST .../:id/submit` (not empty); `POST .../:id/new-version`.
- Admins: `GET /api/admin/sticker-packs` (`status`, `q`) and `/reviews`; `POST .../:id/approve`,
  `/reject` `{reviewNotes?}`, `/status` `{status: approved|active|disabled|blocked}`.

Review: a pack goes `draft` → `pending_review` → `approved` or `rejected`. Only a draft or rejected
version can be changed (`sticker_pack_invalid_state`). An approved pack is changed in a new version;
people see the current one until the new one is approved. Deleting a store pack hides it for good;
deleting a private pack removes it. Deleting an account removes its collection and private packs.

**Cleanup.** The daily job removes a sticker picture older than 24 hours that no collection, pack,
cover, message, bookmark or reaction names.

## Game icons

The app for computers finds the icon of a game on the player's own machine and brings it to the
instance, so no outside art service is asked.

- `POST /api/game-icons` `{image}` (base64): PNG, JPEG or WebP up to 512 KiB, stored as a still WebP
  within 256 x 256. Returns `{id, url}`, the URL absolute.
- Refusals: `validation_failed`, `file_too_large`, `game_icon_invalid_image`, `rate_limited` (10 a
  minute), `game_icon_collection_full` (25,600 per account).
- `GET /api/game-icons/assets/:id.webp` is public (`game_icon_not_found`).
- An account's claim on an icon lasts a year from its last upload; the app uploads again after
  30 days. Unclaimed pictures go with the daily cleanup after 24 hours. Deleting the account removes
  its claims.

## Clients

Clients must keep these.

- Transfers, staged files, drafts and unsent messages belong to one server origin and one account.
  Another account never sees, resumes or sends them.
- A session that was replaced (sign-out, sign-in, new password) never goes on with the new token:
  uploads, downloads and delayed sends check the session before each step. Transfers are paused,
  not deleted.
- The bearer token is only sent to an upload address of the current origin with the exact path
  `/api/files/<id>` (`ticket` in `crates/client/src/files/mod.rs`).
- A server that cannot be reached, `409`, `429` and `5xx` are tried again; a `429` waits as long as the
  server says.
- A resumed download appends only if `Content-Range` starts where the file ends.
- Where `width` and `height` are known, the space is reserved before loading (see
  [embeds.md](embeds.md#sizes-before-loading)).
- Pictures and films are made lighter before they are sent, if somebody did not ask for the original (see
  [clients.md](clients.md#films-that-are-sent)).
- A video with `playable: false` is not tried. It can be saved instead, as can one that fails.

## Where it is

| Path | What |
|---|---|
| `crates/services/src/uploads/` | Staging, turns, finishing |
| `crates/services/src/files.rs` | Names, serving rules, what still shows a file, profile pictures |
| `crates/services/src/media/`, `images/` | JPEG cleaning, ffmpeg, thumbnails, WebP |
| `crates/services/src/storage/` | Cleanup, old media, disk pressure |
| `crates/services/src/stickers/`, `assets.rs`, `game_icons.rs` | Stickers and icons |
| `crates/server/src/http/{files,pictures,stickers,game_icons,storage}.rs`, `jobs.rs` | Routes and jobs |
| `crates/client/src/files/`, `crates/client/src/world/outbox.rs` | How clients send and fetch files, and unsent messages |
| `crates/ui/src/transfers/`, `crates/ui/src/outbox.rs` | Transfers on the screen, and what is kept for the next start |
