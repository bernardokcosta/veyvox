# File & Upload System

## Native transfer and pending-work ownership

The primary client uploads only to its selected current server. New transfers
capture `window.location.origin` and the verified native account ID; their
persisted origin is ownership metadata, never a peer-routing destination. Every
tus request validates its endpoint or exact `/api/files/<id>` URL before adding
Authorization. Locations/resume URLs with foreign scheme/host/port, credentials,
query/hash or another path are refused. Explicit cancel uses one validated native
DELETE with redirects disabled; it never sends the replacement server's bearer
to an old URL.

Upload attempts, including handle lookup/permission/file reads, are individually
owned. Pause, cancel, replacement, removal and session reset invalidate their
callbacks before aborting the transport. Logout/login/password rotation pause
active transfers without deleting files, URLs or IndexedDB handles. Rehydration
does not probe or resume another account/server's work. Native downloads use the
same session/attempt checks before picker, writable, fetch, stream writes and blob
delivery. Range resume must acknowledge the requested offset before appending.

Pending messages and the transfer tray display only current native ownership.
Deferred sends cannot be retried under a replacement session; an old acknowledged
request settles only its exact original bubble, not a new equal-ID draft.
Composer drafts/replies use the existing persisted map, now keyed by current
origin/account/channel. Old unscoped entries remain stored: attachment-backed work
can be recovered only when all retained transfer owners prove the current scope.
Unowned text-only legacy work is not silently adopted by a new login. Storage
denial leaves in-memory work usable and never enables alternate credential routing.

## Temporary backpressure and media-probe recovery

Upload creation stays 30/min/account, PATCH 1,000/min/account, separate from
ordinary navigation. Refusals include actual remaining JSON `retryAfter` and
`Retry-After` (exposed through tus CORS). Client tus retries use the existing
finite schedule, respecting a bounded server wait for 429; exhausted 429/408
remain temporary, preserving file/attachment references and resumable URL.
Ownership/validation failures remain permanent. A refused deferred message
stays available for explicit retry and is not replayed by an `online` event.

The staged retirement helper (`db/retirementFiles.ts`, called by database boot)
never unlinks files inside the schema-migration transaction. It records only
explicitly attributed safe paths in an atomic sidecar, bound to the database,
upload-root/file identities and the actual committed migration hash. Retry checks
all surviving references and identities under the SQLite write lock, refuses
symlinks/junctions and never sweeps unrelated files. Incomplete I/O remains pending
and aborts the boot rather than report complete cleanup.
Existing `deleteUploadFile` callers retain their behavior; the retirement helper
opts into strict errors, an explicit trusted directory and **no implicit thumbnail
deletion**, so a separately referenced thumbnail cannot be removed accidentally.

Optional `checkFfmpeg()` probes `ffprobe -version` with a 5s timeout and 64KiB
output bound. Success stays cached; a failed probe is single-flight and retries
only on demand after 30s. A backwards clock jump restarts a bounded cooldown.
Missing tools, timeouts and other failures remain non-fatal to boot/uploads;
later callers recover without restart. No background backfill changes old media.

Source files:
- `packages/server/src/routes/uploads.ts` -- File serving (cache, security, Range)
- `packages/server/src/routes/files.ts` -- tus protocol endpoints (`/api/files/*`), PRE_CREATE / PRE_PATCH / POST_FINISH hooks, `.tus/` cleanup
- `packages/server/src/utils/thumbnail.ts` -- Image thumbnail generation (sharp), video thumbnail extraction (ffmpeg), image dimension probing, profile image resizing, media metadata extraction (incl. video codec)
- `packages/server/src/utils/jpegMetadata.ts` -- Lossless JPEG metadata strip on upload (EXIF/XMP/IPTC/trailers out; Orientation, ICC, JFIF, Adobe kept)
- `packages/server/src/utils/mediaPlayable.ts` -- `classifyVideoPlayable(mimetype, codec)` web-playability classifier (drives `attachments.playable`)
- `packages/server/src/utils/fileCleanup.ts` -- Referenced-file inventory and file deletion helpers (disk + thumbnail + attachment record cleanup)
- `packages/server/src/utils/storageJanitor.ts` -- Native storage stats, orphan detection, cleanup of unlinked attachments/dangling references/old media and soft-deleted DM channels
- `packages/server/src/utils/storageWorker.ts` -- Hourly timer that runs the janitor
- `packages/server/src/utils/diskPressure.ts` -- Optional age-ordered media cleanup when the disk fills up
- `packages/web/src/stores/transferStore.ts` -- Client transfer manager (uploads via tus-js-client, downloads via fetch + FS Access)
- `packages/web/src/stores/composerStore.ts` -- Per-channel staged transfer IDs, draft text, replyTo
- `packages/web/src/stores/pendingMessageStore.ts` -- Optimistic attachment-bearing message bubbles awaiting transfer completion, and text sends of unknown outcome
- `packages/web/src/stores/pendingMessageRehydrate.ts` -- Orchestrator that fires the deferred `POST /messages` once all transfers in a bubble complete
- `packages/web/src/utils/mediaCompression.ts` -- Photo/video compression on the sender's device before the upload
- `packages/web/src/utils/imageActions.ts` -- Client-side image save-to-disk and copy-to-clipboard actions
- `packages/web/src/utils/cropImage.ts` -- Client-side image cropping pipeline (canvas-based, WebP output)
- `packages/web/src/components/chat/AttachmentRenderer.tsx` -- Native attachment display (images, video, audio, generic files)
- `packages/web/src/components/chat/AttachmentProgress.tsx` -- Radial-progress overlay for in-flight transfers in optimistic bubbles
- `packages/web/src/components/layout/TransferIndicator.tsx` -- Channel-header transfer indicator + global tray panel
- `packages/web/src/components/chat/ImagePreview.tsx` -- Full-screen image preview modal with save/copy/more toolbar and the image's message menu
- `packages/web/src/components/chat/messageImagePreview.ts` -- `useOpenImagePreview`, `MessageImagePreviewContext`, `describeContentImage`: how a message image opens the preview with its message menu
- `packages/server/src/routes/stickers.ts` -- Personal sticker collection, upload (base64 JSON, not tus) and asset serving
- `packages/server/src/routes/stickerStore.ts` -- Sticker packs: storefront, user installs, pack creation/versioning/review flow (admin moderation in `stickerStoreAdmin.ts`)
- `packages/server/src/routes/stickerLibrary.ts` -- Private albums and one album per space
- `packages/server/src/utils/stickerAssets.ts` -- Sticker asset paths, the reference scan and the unused-asset cleanup
- `packages/shared/src/stickers.ts` -- Sticker token grammar (`stickerUrl`, `stickerIdOf`) and limits
- `packages/web/src/components/chat/StickerPicker.tsx`, `StickerUploadForm.tsx`, `StickerUploadPreview.tsx`, `StickerMessage.tsx` -- Picker, batch upload form, sticker message row
- `packages/web/src/utils/stickerMessages.ts` -- What a sticker message is and what a one-line surface shows for it

DB tables: `attachments`, `instance_settings` (upload/sticker limits), `sticker_assets`, `personal_stickers`, `sticker_packs`, `sticker_pack_versions`, `sticker_pack_items`, `user_installed_packs`, `game_icon_assets`, `game_icons`. See [database.md](database.md).

**Out of scope:** Admin storage UI and user management.

**Personal stickers** have their own small upload path, storage directory and cleanup phase; see [section 14](#14-personal-stickers). The tus pipeline and the attachment lifecycle do not handle them.

Personal/pack image uploads authenticate in `onRequest` and enforce the dynamic
JSON envelope (`ceil(configuredStickerBytes / 3) * 4 + 4096`, at most 500 MiB)
on the stream before parsing, including chunked transfers. Source bytes and
decoded pixels are checked again before encoding. Collection names retain
`normalizeStickerName` validation (visible single line, no bidi/control chars).
Pack uploads recheck owner, draft state and the 100-item capacity after all async
encoding/writes and insert atomically; moderation cannot race a late upload.
Native sticker tokens/covers use `utils/publicOrigin.ts`'s current configured
public base (PUBLIC_ORIGIN, HTTPS DOMAIN or localhost fallback).

### Capability Matrix

| Browser | Picker (`showOpenFilePicker`) | Drag-drop FS handle | Save destination handle | Reload survival |
|---------|-------------------------------|---------------------|-------------------------|-----------------|
| Chrome / Edge | yes | yes | yes | Auto-resume |
| Firefox / Safari | — | — | — | Re-pick required |

Paste-from-clipboard yields a `File`, not a handle, on every browser -- never reload-resumable.

---

## 1. Upload Pipeline (tus)

Soundboard clips have a separate validated PCM WAV/base64 path (see
[soundboard.md](soundboard.md)). Their filenames live at the upload root, are
served by the existing upload endpoint and are included in the janitor's
referenced-file set. They have no attachment rows. Deleted clips are reclaimed
as orphans, including space/account deletion cascades.

The server speaks the [tus resumable upload protocol](https://tus.io/protocols/resumable-upload) on `/api/files/*` (see `routes/files.ts`). Uploads are chunked, resumable across tab reload and network drop, and authenticated on every request.

### Endpoint Group: `/api/files/*`

| Method | Path | Purpose | Auth | Hooks |
|--------|------|---------|------|-------|
| `POST` | `/api/files/` | Create upload session. Returns `Location` as a path (`/api/files/<id>`, see below) and `Upload-Expires` (24 h). | JWT | PRE_CREATE: rate limit 30/min/user, size validation (413), filename required in `Upload-Metadata` (400), snowflake assignment |
| `HEAD` | `/api/files/:uploadId` | Resume probe. Returns `Upload-Offset`. | JWT + ownership | -- |
| `PATCH` | `/api/files/:uploadId` | Append bytes at offset. | JWT + ownership | PRE_PATCH: slowloris rate 1000/min/user |
| `DELETE` | `/api/files/:uploadId` | Abort and discard partial bytes. | JWT + ownership | -- |
| `OPTIONS` | `/api/files/` | tus capability advertisement (extensions, max size). | none | -- |

### Storage Layout

| Path | Owner | Contents |
|------|-------|----------|
| `${uploadDir}/.tus/` | tus | In-progress uploads + per-upload `<id>.json` metadata sidecar. |
| `${uploadDir}/` | server | Final files renamed on `POST_FINISH` to `${snowflakeId}${ext}`. |

### POST_FINISH Hook

When the final PATCH completes, the hook:

1. Verifies `metadata.userId === req.user.id` (defense in depth -- ownership was already enforced on PATCH).
2. Runs the JPEG metadata strip and media processing (sharp for images, ffmpeg/ffprobe for video/audio) on the staging file.
3. Renames `${uploadDir}/.tus/<uploadId>` to `${uploadDir}/${snowflakeId}${ext}`, where `ext = path.extname(metadata.originalName).toLowerCase()`, moves the thumbnail next to it and deletes the metadata sidecar.
4. Inserts an `attachments` row with `messageId = NULL` (linked to a message later when the user sends).
5. Returns the new `Attachment` JSON in the final-PATCH response body, so the client can stage the attachment ID without an extra round trip.

### Janitor

| Trigger | Function / Path | Sweeps |
|---------|-----------------|--------|
| User cancels mid-upload | `transferStore.abortUpload` → stops the tus client, then one validated `fetch DELETE` | Immediate cleanup of the `.tus/` payload + sidecar. |
| User discards a paused/failed bubble | `transferStore.abortUpload` → the same `fetch DELETE` | Immediate cleanup of the `.tus/` payload + sidecar. |
| Janitor tick (hourly, first run one hour after start) | `cleanupTusUploads()` | Invokes `@tus/file-store.deleteExpired()` (24 h `Upload-Expires` default, `TUS_EXPIRATION_HOURS`). |
| Janitor tick (hourly) | `cleanupTusStragglers()` | Defensive unlink of any `.tus/` entry whose mtime is older than `TUS_STRAGGLER_SWEEP_HOURS` (48 h default) — catches orphans the tus library missed (payload without sidecar, sidecar without payload). |
| Admin-triggered | `POST /api/admin/storage/cleanup-tus` → `cleanupStaleTusSessions(thresholdMs, dryRun)` | Manual sweep with configurable `maxAgeHours` (default 1 h). Supports preview (`dryRun=true`) before live deletion. |
| Janitor tick, once a day | `cleanupStorage(false)` ([section 8](#8-storage-janitor)) | Includes `getUnlinkedAttachments()`: 1 h grace for finalized attachment rows that were never linked to a message. |

Stats: `getStorageStats()` exposes `staleTusSessions` + `staleTusSize` for the admin Storage Overview, computed via `getStaleTusInfo(60 * 60 * 1000)` — entries with mtime older than 1 h. The display threshold is fixed (matches the cleanup default); the admin route's `maxAgeHours` is what's actually configurable.

### Security

- JWT verified on every tus request (PRE_CREATE, PRE_PATCH, finalize, HEAD, DELETE).
- **Native upload ownership.** Transfers capture the selected server/account and session/attempt generation. Validate the exact current-origin tus URL before attaching the current bearer. A stale transfer cannot resume or cancel using another account's credentials.
- **CORS for the supported web/desktop transport.** The server's `@fastify/cors` registration in `index.ts` permits the tus request headers (`Tus-Resumable`, `Upload-Length`, `Upload-Offset`, `Upload-Metadata`, `Upload-Defer-Length`, `Upload-Concat`, `Upload-Checksum`, `X-HTTP-Method-Override`) and exposes the response headers (`Location`, `Tus-Resumable`, `Tus-Version`, `Tus-Extension`, `Tus-Max-Size`, `Tus-Checksum-Algorithm`, `Upload-Offset`, `Upload-Length`, `Upload-Metadata`, `Upload-Expires`). This does not authorize a foreign upload URL or credential source.
- **`Location` is relative (`relativeLocation: true`).** The server never reconstructs a credentialed upload target from forwarded Host headers. `tusEndpoint` and `resolveTusUrl` preserve the selected scheme/host/port and require the native `/api/files/` shape; resume/cancel refuses foreign or malformed locations before bearer attachment.
- PRE_PATCH ownership check: `metadata.userId === req.user.id`. Required to prevent in-flight upload hijack between session creation and finalize.
- Size validated against `instance_settings.maxUploadSizeBytes` at PRE_CREATE; tus's own `maxSize` is set as defense-in-depth.
- Original filename round-trips through tus metadata (base64-encoded per spec); the on-disk filename uses snowflake + sanitized extension only.

---

## 2. MIME Type Handling

### Extension-to-MIME Map (`EXT_MIMETYPES`)

Used as fallback when serving files without a DB record (thumbnails, orphans).

| Category | Extensions | MIME types |
|----------|-----------|------------|
| Images | `.webp`, `.jpg`, `.jpeg`, `.png`, `.gif`, `.svg`, `.avif`, `.tiff`, `.bmp`, `.ico` | `image/webp`, `image/jpeg`, `image/png`, `image/gif`, `image/svg+xml`, `image/avif`, `image/tiff`, `image/bmp`, `image/x-icon` |
| Video | `.mp4`, `.webm`, `.mov` | `video/mp4`, `video/webm`, `video/quicktime` |
| Audio | `.mp3`, `.ogg`, `.wav`, `.flac`, `.aac`, `.opus` | `audio/mpeg`, `audio/ogg`, `audio/wav`, `audio/flac`, `audio/aac`, `audio/opus` |
| Documents | `.pdf` | `application/pdf` |

Fallback MIME for unknown extensions: `application/octet-stream`.

### Resizable Image Types (`RESIZABLE_MIMETYPES`)

Only these MIME types receive thumbnail generation:

```
image/jpeg, image/png, image/webp, image/gif, image/avif, image/tiff
```

**Not resizable:** `image/svg+xml`, `image/bmp`, `image/x-icon` -- these are served as-is.

---

## 3. Media Processing

Processing occurs inline during upload, before the response is sent. All processing is non-fatal -- failures are logged but the upload still succeeds.

### JPEG Metadata Strip

**Condition:** `mimetype === 'image/jpeg'`. Runs first, on the staging file, before thumbnails and probes read it.

`jpegMetadata.ts:stripJpegFileMetadata` removes what a phone photo carries that its sender rarely means to publish (GPS position, capture time, device model and serial). It is **lossless**: it rewrites the segment list and copies the compressed scan data byte for byte, so the pixels are exactly the uploaded ones (sharp would re-encode).

| Kept | Dropped |
|---|---|
| Decoder segments (DQT, DHT, SOFn, SOS, DRI, ...) | APP1: EXIF, XMP |
| APP0 JFIF | Other APPn: IPTC (APP13), MPF, maker data |
| APP2 `ICC_PROFILE` chunks (colour) | COM comments |
| APP14 `Adobe` (CMYK/YCCK colour transform) | Everything after EOI: HDR gain maps, motion-photo videos |
| EXIF `Orientation`, rewritten as a minimal APP1 | |

The pixels are not rotated, so the `Orientation` tag is kept for the browser to display the photo upright. A photo with a gain map or motion clip keeps its base picture and loses the HDR boost or the clip. A file that is not a complete, well-formed JPEG, or has nothing to remove, is left as uploaded; any error is logged and non-fatal.

The attachment's `size` is the committed file's own size (`fs.statSync`), not the declared `Upload-Length`, since the strip shrinks the file.

Not covered: other image formats (PNG, WebP, AVIF carry EXIF rarely and are kept as uploaded), profile images (`resizeProfileImage` re-encodes, dropping metadata, only when it resizes), and attachments that existed before the strip.

### Image Processing

**Condition:** `isResizableImage(mimetype)` returns true

1. **Thumbnail generation** (`thumbnail.ts:generateThumbnail`)
   - Skip if the displayed width <= 800px (`THUMBNAIL_MAX_WIDTH`)
   - Skip if animated (GIF with `metadata.pages > 1` -- Sharp would flatten to single frame)
   - Apply the EXIF `Orientation` tag (`autoOrient()`), then resize to max 800px width, `withoutEnlargement: true`
   - Output: WebP at quality 80 (`THUMBNAIL_QUALITY`)
   - Filename: `${snowflakeId}_thumb.webp` (via `thumbFilename()`)
   - Returns `null` if skipped or on error

2. **Dimension probing** (`thumbnail.ts:probeImageDimensions`)
   - Uses `sharp(filepath).metadata().autoOrient` to extract the displayed `width` and `height`
   - Works for all formats including animated GIFs

**EXIF orientation.** Phone cameras store a portrait photo as landscape pixels plus an EXIF `Orientation` tag. Browsers honour the tag on the original, but sharp drops all metadata from its output. So every size and pixel the pipeline produces is taken *as displayed*: the thumbnail is rotated upright, and the stored `width`/`height` are the oriented ones, which is the box the client reserves. Without this, a portrait photo showed on its side in the channel and upright in the preview.

### Video Processing

**Condition:** `mimetype.startsWith('video/')`

1. **Thumbnail extraction** (`thumbnail.ts:generateVideoThumbnail`)
   - Requires ffmpeg on system PATH (see "ffmpeg Availability")
   - Extracts a single frame using ffmpeg, trying seek times `['1', '0']` (falls back to 0s for short clips)
   - ffmpeg command: `-ss {time} -i {filepath} -frames:v 1 -f image2pipe -vcodec png -`
   - Frame is piped to stdout as PNG buffer (max 50 MB)
   - The PNG frame is then processed through sharp:
     - Dimensions read from frame metadata (rotation-corrected by ffmpeg)
     - Resized to max 800px width, converted to WebP quality 80
   - Returns `{ thumbnailFilename, width, height }` (dimensions are from the original frame, not the thumbnail)

2. **Metadata probing** (`thumbnail.ts:probeMediaMeta`)
   - ffprobe for dimensions + codec: `-select_streams v:0 -show_entries stream=width,height,codec_name -of json`
   - ffprobe for duration: `-show_entries format=duration -of json`
   - Duration rounded to 2 decimal places
   - If thumbnail extraction failed, dimensions fall back to ffprobe values
   - Returns `codec` (the primary video stream's `codec_name`) when available

3. **Web-playability classification** (`mediaPlayable.ts:classifyVideoPlayable`)
   - The finish hook calls `classifyVideoPlayable(mimetype, codec)` and stores the result in `attachments.playable` (tri-state, see below).
   - The browser `<video>` element can't decode every uploaded format. The dominant failure case is a macOS screen recording — a `video/quicktime` (.mov) container holding an **HEVC (H.265)** stream — which Chromium, Firefox and stock Electron can't decode. The file uploads fine and a server-side ffmpeg poster is generated, but inline playback silently fails (stuck at 0:00 with no error).
   - `attachments.playable` is a deliberate tri-state:
     - `0` / `false` — codec is confidently undecodable in mainstream browsers (HEVC, ProRes, WMV, MPEG-1/2, etc.). The client renders a download fallback card directly, no flash of a dead player.
     - `1` / `true` — web-standard codec (H.264/AVC, VP8/VP9, AV1, Theora) in a web container (`video/mp4`, `video/webm`, `video/ogg`). Plays inline.
     - `NULL` — unknown / optimistic. Codec couldn't be probed (ffmpeg absent or probe failed), or it's a web-safe codec in a container with inconsistent cross-browser support (H.264 in .mov). The client attempts inline playback and degrades via the `<video>` `onError` handler.
   - `false` is never widened beyond codecs known to fail everywhere, so an instance without ffmpeg keeps prior behaviour (attempt playback) rather than regressing every video to "unplayable".
   - **The verdict is computed Chromium-first and is not authoritative per-client.** Web-playability of HEVC is browser-dependent — WebKit (Safari/iOS) decodes it via the OS while Chromium/Firefox/Electron don't. The client therefore treats `playable === false` as "needs a capability check": it pre-renders the fallback only when the current browser also can't decode the format (`BROWSER_SUPPORTS_HEVC` in `AttachmentRenderer.tsx`). See §9 Attachment Rendering.

### Audio Processing

**Condition:** `mimetype.startsWith('audio/')`

1. **Duration probing** (`thumbnail.ts:probeMediaMeta`)
   - ffprobe for duration only (same command as video duration)
   - No thumbnail or dimension extraction

### ffmpeg Availability

- Checked by `checkFfmpeg()` via `execFile('ffprobe', ['-version'])` with 5s timeout
- Success is cached; a failure is retried on demand after 30s
- If unavailable: video thumbnails and all media metadata extraction are silently disabled
- All ffmpeg/ffprobe calls use 10-second timeout (`FFMPEG_TIMEOUT`)

---

## 4. Profile Image Resizing

Profile images (user, bot and webhook avatars, banners, space icons) use the general upload pipeline but are additionally resized server-side after the user/space update.

### `thumbnail.ts:resizeProfileImage(filepath, type)`

| Type | Max dimension (px) |
|------|--------------------|
| `avatar` | 256 |
| `icon` | 256 |
| `banner` | 1280 |

**Behavior:**
- Uses sharp with `{ animated: true }` to preserve GIF animation, and applies the EXIF orientation
- No-op if image width is already <= max dimension
- Writes to temp file (`filepath + '.tmp'`), then atomically renames (`fs.renameSync`) to avoid corruption
- Non-fatal: on error, original file is preserved, temp file cleaned up

### Profile Upload Lifecycle

When a user sets an avatar/banner or a space sets an icon/banner:

1. Client uploads the file through `/api/files/` (creates the attachment record)
2. Client sends `PATCH /api/users/@me` or `PATCH /api/spaces/:id` with the filename
3. Server strips `/api/uploads/` prefix if present and checks that a new image is the caller's own loose upload (`isOwnLooseUpload`)
4. New attachment record removed (`deleteAttachmentByFilename`; the reference now lives in the `users`/`spaces` table)
5. Replaced file deleted from disk when nothing else references it (`deleteUnreferencedUploadFiles`)
6. File resized in-place via `resizeProfileImage`

The attachment record for profile images is intentionally deleted -- the authoritative reference moves to the `users.avatar`/`users.banner` or `spaces.icon`/`spaces.banner` column. A group DM icon is claimed the same way (`dm_channels.icon`) but is not resized.

### Mobile Transfer-Chrome Surfaces

In-flight transfers (chat attachments, profile/banner uploads) are surfaced via the shared `TransferIndicator` component. Mount points:

- **Chat header (desktop):** every `MainContent.tsx` header variant — DM, group DM, space text channel, voice; and `CallHeader.tsx` during a DM call.
- **Chat header (mobile):** `MobileChatScreen.tsx` mounts `<TransferIndicator />` in its custom header.
- **Settings/Instance screens (mobile):** mounted via `MobileScreenHeader.tsx`'s `rightActions` slot on every settings screen — `MobileSettingsScreen` (hub + each direct panel), `MobileInstancePanel`, and the seven `settings-instance-*` sub-panel wrappers in `MobileShell.tsx`. This guarantees that a profile-picture or banner upload triggered from settings has visible progress chrome and an abort affordance regardless of the user's current screen.

The component is lightweight when idle — the underlying `transferStore` Map subscription is a single `useMemo` over `Array.from(...).filter(t => t.tray)`, and the rendered button is a small icon (no badge) until at least one transfer is active. Safe to mount on every settings screen without performance impact.

The dropdown panel uses `touchstart` + `mousedown` listeners for click-outside dismissal so a single tap on iOS Safari closes the tray. Panel width is `min(300px, app viewport width - 16px)` to prevent right-edge clipping on narrow viewports while keeping the desktop panel size unchanged.

---

## 5. Thumbnail Generation Details

### Filename Convention

```
thumbnail.ts:thumbFilename(original)
  input:  "1234567890123456.png"
  output: "1234567890123456_thumb.webp"
```

Strips the original extension, appends `_thumb.webp`.

### Parameters

| Parameter | Value |
|-----------|-------|
| Max width | 800px (`THUMBNAIL_MAX_WIDTH`) |
| Format | WebP |
| Quality | 80 (`THUMBNAIL_QUALITY`) |
| Enlargement | Disabled (`withoutEnlargement: true`) |

### When Thumbnails Are NOT Generated

- Image width <= 800px (already small enough)
- Animated images (GIF with multiple pages) -- Sharp would strip animation
- SVG, BMP, ICO (not in `RESIZABLE_MIMETYPES`)
- ffmpeg unavailable (video thumbnails only)
- Any processing error (non-fatal, logged)

---

## 6. File Serving

### Endpoint: `GET /api/uploads/:filename`

| Property | Value |
|----------|-------|
| Auth | None (public) |
| Path safety | `path.basename(filename)` prevents directory traversal |

### MIME Resolution Priority

1. `attachments.mimetype` from DB (lookup by filename)
2. `EXT_MIMETYPES` map (extension-based fallback for thumbnails/orphans)
3. `application/octet-stream` (final fallback)

### Response Headers

| Header | Value | Purpose |
|--------|-------|---------|
| `Cache-Control` | `public, max-age=31536000, immutable` | 1-year cache, immutable (filenames are snowflake-based, never reused) |
| `Content-Type` | Resolved MIME type | |
| `X-Content-Type-Options` | `nosniff` | Prevents MIME sniffing |
| `Content-Security-Policy` | `default-src 'none'; style-src 'unsafe-inline'; img-src 'self'` | Prevents script execution in uploaded files |
| `X-Frame-Options` | `DENY` | Prevents iframe embedding |
| `Accept-Ranges` | `bytes` | Advertises Range support |
| `Content-Length` | File size in bytes | |

**The served-file policy is enforcing, and it owns the response.** The app-wide
CSP hook in `index.ts` attaches the app policy only when a route has not
already set `Content-Security-Policy`, so it stands aside here rather than
overwriting a sandbox with something looser. Any future route that sets
an enforcing policy takes on the same ownership: the app policy will not be
merged into it. One case is worth knowing about because it is easy to get
backwards: the 404 branch returns before these headers are set, so a request
for a missing file gets the ordinary app policy, not the sandbox. Both are
asserted in `test/http-security-headers.test.ts`. Full construction and rollout
state in `docs/systems/web-security.md`.

### Content-Disposition (Forced Download)

Files that trigger `Content-Disposition: attachment`:
- **SVGs** (`image/svg+xml`) -- prevents XSS via inline SVG rendering
- **Non-media files** (anything not `image/*`, `video/*`, or `audio/*`)

Filename is URI-encoded: `attachment; filename="${encodeURIComponent(originalName)}"`.

### Range Requests (A/V Seeking)

When `Range` header is present:
1. Parse `bytes=start-end` (end defaults to `fileSize - 1` if omitted)
2. Set `Content-Range: bytes start-end/totalSize`
3. Set `Content-Length` to chunk size
4. Return `206 Partial Content` with `fs.createReadStream({ start, end })`

Without Range header: streams entire file with `200 OK`.

---

## 7. File Cleanup Utilities

### `fileCleanup.ts:deleteUploadFile(filename, options?)`

Deletes a file and its thumbnail from disk.

```
path.basename(filename)  -- directory traversal prevention
fs.unlinkSync(filePath)  -- tolerates ENOENT
fs.unlinkSync(thumbPath) -- skipped with includeThumbnail: false, silently ignored if missing
```

`options` also takes `strict` (I/O errors throw) and `directory`, used by the retirement helper.

### `fileCleanup.ts:deleteAttachmentFiles(rows)`

Batch post-commit deletion delegates to `deleteUnreferencedUploadFiles`, which checks the shared native reference inventory before
calling `deleteUploadFile`. A retained profile, message attachment, soundboard file
or thumbnail prevents deletion; an auto-thumbnail still held separately survives
deletion of an otherwise unreferenced main file. Migration-owned strict deletion
keeps its separately verified targeted plan, not a general orphan scan.

### `fileCleanup.ts:deleteAttachmentByFilename(filename)`

Deletes the attachment DB record and its thumbnail from disk. Used when profile images are set/replaced (the reference moves to `users`/`spaces` tables).

```
1. Look up attachment record by filename
2. Delete attachment DB record (only a newly authorized loose image is claimed)
3. Delete its thumbnail only if no native holder remains
```

Idempotent: no-op if no record exists.

Native profile and space updates reuse `isOwnLooseUpload`, the same ownership check as bot
and webhook avatars (`resolveAvatarUpload`): a new local image must be the actor's upload with neither message holder.
The shared file cleanup module owns the janitor's existing reference inventory,
URL normalization and post-commit deletion check, not a second image store.
Mutators normalize both accepted local forms before comparison, claim the attachment
once before resizing and never resize a same-file repeat. The janitor's existing
profile/reference inventory is also used to avoid deleting a replaced image that
another profile, space, DM or message still holds. Group icons also refuse an
attachment already claimed by a message. Bot/user tombstones and native message/
channel/space deletion use the same surviving-reference protection. Janitor orphan,
dangling and old-media cleanup cannot erase separately referenced thumbnails.
This does not change public
uploaded-file read access or authorize arbitrary local filesystem paths.

---

## 8. Storage Janitor

### File Classification

`storageJanitor.ts:classifyFile()` categorizes files by extension for storage stats:

| Category | Extensions |
|----------|-----------|
| `image` | `.jpg`, `.jpeg`, `.png`, `.gif`, `.webp`, `.svg`, `.ico`, `.bmp`, `.avif` |
| `video` | `.mp4`, `.webm`, `.mov`, `.avi`, `.mkv` |
| `audio` | `.mp3`, `.ogg`, `.wav`, `.flac`, `.aac`, `.m4a`, `.opus` |
| `document` | `.pdf`, `.doc`, `.docx`, `.xls`, `.xlsx`, `.ppt`, `.pptx`, `.txt`, `.csv`, `.json`, `.xml` |
| `other` | Everything else |

### Referenced File Detection

Both functions live in `utils/fileCleanup.ts`. **`getReferencedFilenames()`** builds a set of all filenames that should exist on disk:
- Everything `getProfileReferencedFilenames()` returns (below)
- Soundboard clips (`soundboard_sounds.filename`)
- Attachment filenames (`attachments.filename`)
- Attachment thumbnails (`attachments.thumbnailFilename` where not null)
- Files and thumbnails a bookmark holds (`bookmark_attachments`)

All values are `path.basename()`-normalized.

**`getProfileReferencedFilenames()`** is a subset: user avatars/banners, space icons/banners, icons of group DMs that are not soft-deleted, and webhook avatars (the current one and those old messages still show). Used to protect profile images during cleanup.

### Unlinked Attachment Detection

`getUnlinkedAttachments()` finds attachment records where:
- `messageId IS NULL` AND `dmMessageId IS NULL` (never linked to a message)
- `createdAt < (now - 1 hour)` (`UNLINKED_AGE_MS = 3,600,000ms`)
- Filename is NOT in profile-referenced set (protects in-use profile images)

These are files uploaded but never sent in a message (abandoned uploads, profile images whose attachment record should have been cleaned up).

### Dangling Attachment Detection

`getDanglingAttachments()` finds attachment records whose message no longer exists:
- Space messages: `attachments.message_id IS NOT NULL` but no matching `messages.id`
- DM messages: `attachments.dm_message_id IS NOT NULL` but no matching `dm_messages.id`

Uses raw SQL with LEFT JOIN for efficiency.

### Storage Stats (`getStorageStats()`)

Returns `StorageStats` object:

```typescript
{
  totalFiles: number;        // All files on disk
  totalSize: number;         // Total bytes on disk
  referencedFiles: number;   // Files with DB references
  referencedSize: number;    // Bytes of referenced files
  orphanedFiles: number;     // Files on disk with no DB reference
  orphanedSize: number;      // Bytes of orphaned files
  unlinkedAttachments: number; // DB records with no message link (>1h old)
  unlinkedSize: number;
  danglingAttachments: number; // DB records pointing to deleted messages
  danglingSize: number;
  staleTusSessions: number;  // .tus/ entries with mtime older than 1h
  staleTusSize: number;
  breakdown: StorageBreakdown[]; // Per-category {type, count, size}, sorted by size desc
}
```

### Cleanup Routines

#### `cleanupStorage(dryRun: boolean) -> CleanupResult`

Native cleanup phases:

Orphan, unlinked and dangling candidates are collected in batches. Each file
deletion batch reads one fresh surviving-reference inventory **after** that phase's
successful DB mutations; it does not rebuild a full attachment/profile inventory
for every file. Old-media cleanup uses the same batch path. Empty batches perform
no reference scan. Shared original/thumbnail holders remain protected; dry-run
does not mutate rows or files. Query-count regressions enforce constant inventory
scans per phase rather than timing-sensitive performance thresholds.

**Phase 1: Orphaned disk files** -- Files on disk not referenced by any DB record (attachment, profile).
- Deletes file + thumbnail via `deleteUploadFile`

**Phase 2: Unlinked attachment records** -- Attachment DB records with no message link, older than 1 hour.
- If file is used as a profile image: keep file, delete only the thumbnail and DB record
- If file is not a profile image: delete file, thumbnail, and DB record

**Phase 3: Dangling attachment records** -- Attachment DB records pointing to deleted messages.
- Deletes file, thumbnail, and DB record

**Phase 4: Unused sticker assets** -- `cleanupUnusedStickerAssets` in `utils/stickerAssets.ts`; see [section 14](#14-personal-stickers), "Cleanup".
- Deletes the asset row and its file when nothing on this instance names it and the row is past its 24-hour grace period
- Deletes temporary sticker files older than one hour
- Its counts are added to `deletedFiles` and `freedBytes`; it removes no attachment records

**Phase 5: Game icons** -- `cleanupGameIconAssets`; see [section 15](#15-game-icons), "Retention". Counted the same way.

#### `cleanupOldMedia(maxAgeDays: number, dryRun: boolean) -> CleanupResult`

Age-based media cleanup:
- Finds attachments where `(message_id IS NOT NULL OR dm_message_id IS NOT NULL) AND created_at < cutoff`
- Skips files used as profile images
- Deletes file, thumbnail, and DB record

#### Disk-pressure cleanup (`utils/diskPressure.ts`)

Off by default; configured in the admin settings (`diskCleanup*`, see [admin.md](admin.md)). A worker checks the disk that holds `UPLOAD_DIR` 30 seconds after start and then every 15 minutes. Once usage reaches the threshold it runs `cleanupStorage` and the stale tus sweep, and when usage is still at the threshold it deletes the oldest message attachments (`deleteOldestMedia`) until usage falls below the target, never touching one newer than the minimum age or used as a profile image. A sweep considers at most 20,000 attachments and re-reads the disk every 20 deleted files.

#### `CleanupResult`

```typescript
{
  dryRun: boolean;
  deletedFiles: number;
  freedBytes: number;
  deletedAttachmentRecords: number;
  errors: string[];
}
```

When `dryRun = true`: counts are computed but no files/records are deleted.

### Native Soft-Deleted DM Channel Purge

`cleanupSoftDeletedDmChannels()` hard-deletes DM channels that were soft-deleted more than 24 hours ago. Cascades in transaction:

```
1. Collect message IDs and attachment filenames
2. Transaction:
   - Delete dm_reactions (by message IDs)
   - Delete embeds (by message IDs)
   - Delete attachments DB records (by message IDs)
   - Delete dm_messages
   - Delete dm_members
   - Delete read_states
   - Delete dm_channels record
3. Delete only now-unreferenced attachment files from disk (outside transaction)
```

### Admin Endpoints

The admin routes (`routes/admin.ts`) expose the janitor functions via REST:

| Endpoint | Method | Function |
|----------|--------|----------|
| `GET /api/admin/storage/stats` | GET | `getStorageStats()` |
| `GET /api/admin/storage/orphans` | GET | `getOrphanedFiles()` |
| `POST /api/admin/storage/cleanup` | POST | `cleanupStorage(dryRun)` |
| `POST /api/admin/storage/cleanup-media` | POST | `cleanupOldMedia(maxAgeDays, dryRun)` |
| `POST /api/admin/storage/cleanup-tus` | POST | `cleanupStaleTusSessions(maxAgeHours * 3600 * 1000, dryRun)` |
| `GET /api/admin/storage/disk` | GET | `getDiskPressureStatus()` |
| `POST /api/admin/storage/disk/sweep` | POST | `sweepDiskPressure()` (`409 disk_cleanup_disabled` when off) |

All require JWT + admin role. See `docs/systems/api.md` for request/response formats.

---

## 9. Client-Side Architecture

Three stores with strict separation of concerns:

| Store | Source file | Ownership |
|-------|-------------|-----------|
| `transferStore` | `packages/web/src/stores/transferStore.ts` | Every byte transfer (uploads + downloads). Source of truth for the global tray. Persists metadata via `transferStore@v1`; selected-server/account/session/attempt ownership is checked before bearer attachment or async result application. |
| `composerStore` | `packages/web/src/stores/composerStore.ts` | Per-channel staged transfer IDs + draft text + replyTo. Replaces `MessageInput` component-local state. Persists via `composerStore@v1`. |
| `pendingMessageStore` | `packages/web/src/stores/pendingMessageStore.ts` | Composed-but-not-yet-sent bubbles, keyed by `clientId`: messages with attachments from the moment they are sent, and text whose send got no answer ("Text sends in the queue"). Persists via `pendingMessageStore@v1`. |

### Attaching Files to the Composer

Three entry points feed `MessageInput.enqueueFile` (eager `startUpload`, then `composerStore.attach`): the attach button, paste of an image, and drag-and-drop.

**Drop zone.** The drop target is the whole chat region, not the input pill: the composer's parent element (the channel or DM column, the voice-channel chat panel), found as `composerEl.parentElement`, the same element that already receives `--composer-clearance`. `hooks/useFileDropZone.ts` attaches native `dragenter`/`dragover`/`dragleave`/`drop` listeners to it and returns whether a file drag is over it. Only drags whose `dataTransfer.types` contain `Files` count, so selected text and in-app drags (channel reordering, voice user moves) neither show the overlay nor are consumed. While one is over the region, `ChatDropOverlay` is portaled into that element: a `.drop-scrim` (blur plus tint, `z-[140]`, above the composer at `z-[110]`) with a dashed frame and a `.glass-bubble` label (`chat:composer.dropTitle` / `dropHint`). The overlay takes no pointer events, and enter/leave are counted, so crossing child elements does not flicker. The overlay stays up for as long as the drag is over the region, however still the pointer is (`dragover` is not repeated on every platform, so nothing expires on a timer); it goes on `dragleave` of the region, on `drop`, or on a window `dragend`/`drop` for a drag that ends elsewhere.

The zone is enabled only when the user may send and attach (`SEND_MESSAGES` and `ATTACH_FILES`, always in DMs); otherwise no listener is attached and the browser's default drop behaviour is unchanged. The pill carries no drop handlers of its own: an event on it bubbles to the region, and a second handler would attach every file twice. The drop handler reads `DataTransfer.items` synchronously (Chromium upgrades them to `FileSystemFileHandle` for resume-across-reload; other browsers fall back to `files`), then focuses the textarea. Dropped folders are not filtered out.

**Compression and documents.** `enqueueFile` first shrinks a photo or video on the sender's device (`utils/mediaCompression.ts`), then uploads the result. Photos (JPEG, PNG, WebP, BMP; not animated) of at least 350 KB are re-encoded at quality 0.85 with the longest side capped at 2560 px: JPEG stays JPEG, the rest becomes WebP. Videos from 8 MB to 400 MB and at least 2 Mbps are re-encoded at up to 720p with WebCodecs, to H.264/AAC in MP4 or else VP9/Opus in WebM. The original is sent when the browser cannot encode, when anything fails, or when the result is not at least 10% smaller. While a file is prepared the composer shows a tile with its progress, "send original" and cancel. A compressed file has no resume handle, because the stored handle points at the original bytes.

### Optimistic Bubble Lifecycle

1. User attaches a file -> `transferStore.startUpload` (eager, fires before Send) -> the new transferId joins `composerStore[channelId].stagedTransferIds`.
2. User clicks Send -> `pendingMessageStore.append({ ... transferIds })` -> `composerStore.clear`. The bubble renders in `MessageList` at its `createdAtLocal` position.
3. The orchestrator (`packages/web/src/stores/pendingMessageRehydrate.ts`) subscribes to the stores and reads `listReadyForDeferredSend()`; once every transfer in the bubble is `completed` with an `attachmentId`, it fires `POST /messages` with the collected `attachmentIds` and removes the bubble on success.
4. WS echo dedup: a real message whose channel/content/sorted attachmentIds match a currently owned pending bubble settles the oldest matching bubble (`pendingMessageStore.matchAndRemove`, FIFO tiebreaker). Native upload ownership proves attachment provenance; an equal ID on a different account/server cannot settle or display older pending work. Until acknowledgement, the bubble uses the current native account only when its ownership is proven.
5. Failure: bubble flips to `state: 'failed'`. Retry re-runs failed transfers only; discard aborts everything and clears the bubble.

### Text sends in the queue

Text goes out directly (`chatStore.sendMessage`, a `temp_*` row). A refusal (4xx) rolls it back and the composer restores the draft. When no answer arrives (network failure, timeout, 5xx) the message may have been stored, so it joins the queue as a bubble without transfers, under the `clientId` of that first request, and the draft is not restored. This happens only when the server said `supportsSendKeys` in `ready`; with an older one the draft comes back as before.

- Every attempt of a bubble, text or upload, carries its `clientId`, so the server answers a repeat with the stored message instead of writing a second one (api.md, "Repeating a send"). `404 message_not_found` settles the bubble: the message was stored and deleted.
- Online, a text bubble is repeated once at once. Otherwise, and when that fails, it shows "Not sent" with Retry and Discard.
- A failed bubble is repeated on its own on the browser's `online` event and on each `ready`: at most 3 times, and only while it is under 15 minutes old. A refused one is never repeated without the user. Without `supportsSendKeys` the older rule stands: one repeat of an upload's message on `online`.
- Each channel's failed bubbles go out one after the other, in the order they were written; one that fails again leaves the rest for the next occasion.
- A text bubble is dropped after 6 days, before the server forgets its key.
- A send belongs to the session that made it: after a sign-out it neither joins the queue nor is repeated for another account.

### Reload Survival

- `transferStore`, `composerStore`, `pendingMessageStore` all use Zustand `persist` against versioned `localStorage` keys (`transferStore@v1`, `composerStore@v1`, `pendingMessageStore@v1`).
- The composer saves the id of the message being replied to. After a reload `useRestoredReply` finds that message in the loaded history, or asks messages-around for it once, and makes it the live reply again. A deleted or unreadable target is forgotten; a network failure keeps it for the next visit.
- File handles (Chrome/Edge picker + drag-drop only) are persisted to IndexedDB via `idbHandles.ts` keyed by `transfer.fileHandleId`. Permission is re-prompted on resume only when the explicit Resume click provides a user-gesture; the boot path queries silently and never prompts.
- Bytes themselves never persist. On unsupported browsers the user re-picks (uploads) or restarts (downloads).
- TTL: pending bubbles whose `tusExpiresAt` is past are dropped on rehydrate with a one-time toast.
- All-transfers-already-complete branch: if every transferId in a rehydrated pending bubble already has an `attachmentId`, the deferred `POST /messages` fires immediately on app start.

#### Boot-time normalization

On store rehydrate, `transferStore.restoreSession` retains a pending boot pass.
It demotes leaked active work but does not probe handles while native identity is
unknown or the token is missing. Confirmed `loadUser`, WS `setUser` and `initSession`
retry that same pass; only matching native account/current-server work may proceed.
The pass is consumed before asynchronous probes so simultaneous confirmations do
not double-resume; later profile/password updates never resume manually paused work.
The existing `normalizeRehydratedTransfers` then applies:

1. Any transfer left in `'active'` state (defensive — `partialize` already filters most) is demoted to `'paused'`. No live worker exists post-reload.
2. For each `'paused'` transfer, if the bytes are unrecoverable (upload with no `fileHandleId`; download with no `destFileHandleId`), the transfer is marked `'failed'` with an actionable message ("File no longer available — discard and re-upload" / "Download cannot resume — bytes lost. Restart the download."). The UI then surfaces the discard control instead of a misleading paused state.
3. For each `'paused'` transfer with a stored handle, the rehydrate path *silently* queries permission via `queryHandlePermission` (never calls `requestPermission`, so no user-gesture is required and no prompt appears). If `'granted'`, the transfer auto-resumes on the next tick. If `'prompt'` or `'denied'`, it stays paused — the user's click on Resume provides the user-gesture for `requestPermission`.

Idempotent: re-running is harmless (already-resumed transfers move to `'active'`, no-op for completed/failed).

The paused state is visually distinct in `AttachmentProgress.tsx`: desaturated grey conic-gradient ring with a centered pause-icon disk (instead of the mint ring + percentage text used while active), so the user can immediately tell "nothing is happening" from "in progress".

### Attachment Rendering (`AttachmentRenderer.tsx`)

URL resolution for attachment/thumbnail:
- If filename starts with `http` or `/`: used as a public absolute URL/path, never an alternate credential route
- Otherwise: prefixed with `/api/uploads/`

| MIME category | Rendering |
|---------------|-----------|
| `image/*` | `<img>` with click-to-preview, lazy loading, aspect ratio from width/height, max 400x300px, uses thumbnail if available; `data-original-src` names the original, which the image menu's copy/save/open act on (`describeContentImage`) |
| `video/*` | `VideoAttachment` sub-component. Playable (`playable !== false`): `<video src>` with native controls, poster from thumbnail, preload `none` (with dimensions) or `metadata` (without), max 400px wide / 300px tall, with an `onError` handler that falls back to the download card. Unplayable (`playable === false`, e.g. HEVC .mov): renders the download card directly — poster (if any) under a "Can't play here — download" overlay, plus filename, duration, size and a one-tap download. **Browser-aware:** the `playable === false` verdict is computed Chromium-first, so the client only pre-fails when *this* browser also can't decode the format. WebKit (Safari/iOS) decodes HEVC via the OS, so a Safari user still gets inline playback (gated on `BROWSER_SUPPORTS_HEVC`, a one-time `canPlayType` probe for `hvc1`/`hev1`); the `onError` handler remains the safety net. Never a silently broken player. |
| `audio/*` | Audio card with icon, filename, size, `<audio>` with native controls, preload `metadata`, max 420px wide |
| Other | Download link card with file icon, filename (link-styled), size |

### Image Preview (`ImagePreview.tsx`)

Full-screen overlay (`z-[200]`) with `bg-surface-overlay` backdrop.

- Opens via `useUIStore.openImagePreview(url, menuSource?)`, triggered by clicking an image attachment (`AttachmentRenderer`), an image embed (`ImageEmbed`) or a sticker (`StickerMessage`)
- Shows full-resolution image (not thumbnail) -- max 90vw x 90vh, `object-contain`
- Toolbar (top-right): Save, Copy, More actions (⋯), Close buttons
- Click backdrop to close, click image to prevent close propagation
- Managed by `activeModal === 'imagePreview'` state

**Menu.** A right click on the image, or the ⋯ button (a second press closes it), opens the same menu a right click on the image offers in the chat. The three openers go through `useOpenImagePreview()` (`components/chat/messageImagePreview.ts`). A sent `Message` provides `MessageImagePreviewContext`; through it the preview receives an `ImagePreviewMenuSource`: the message as `owner`, and `buildItems()`, which reads the message's latest render and runs the message menu builder for that image. The image data comes from `describeContentImage` on the clicked `<img>`, the same reading a right click in the chat does, except that the URL is the original the preview shows. The menu is built when it opens, so it reflects the reactions and permissions of that moment. With no source (a pending message, an image outside a message) it falls back to `buildImageMenuItems` alone. Reply, Edit Message and the reaction picker close the preview first, since their result shows in the chat; quick reactions, copies and Mark Unread leave it open. When the owning message unmounts (deleted, channel switched), it calls `closeImagePreviewOf(owner)`, which closes the preview only if that message opened it. The context menu's click-away layer (`z-[199]`) sits below the preview, so the preview handles that case itself: a press on the preview while the menu is open closes the menu and nothing else.

---

## 10. Client-Side: Image Actions

### `imageActions.ts:saveImage(url, filename?)`

Downloads an image through the transfer manager ([section 13](#13-download-pipeline)):

```
1. Derive filename from URL (last path segment) or use provided name
2. transferStore.startDownload(url, { filename, mimetype: 'image/*', tray: true })
3. Fallback when the transfer fails: window.open(url) + toast "Opened in new tab"
```

### `imageActions.ts:copyImageToClipboard(url)`

Copies image to clipboard as PNG:

```
1. GIF detection (by URL extension or Tenor/Klipy/GIPHY domain pattern):
   - If GIF: copy URL as text instead (preserves animation)
2. fetch(url) -> blob
3. If response type is image/gif: copy URL as text
4. If PNG: use blob directly
5. Otherwise: convert to PNG via canvas (drawImage -> toBlob('image/png'))
6. navigator.clipboard.write([ClipboardItem({ 'image/png': pngBlob })])
7. Fallback on error: copy URL as text
```

Every outcome ends in a toast (`chat:feedback.*`): "Copied image" (success), "Copied GIF link" (success), "Copied image link" (info, the fallback), or "Couldn't copy the image" (warning) when the clipboard refuses even text. That last case covers a page outside a secure context (plain http on a LAN address), where `navigator.clipboard` does not exist. The function never rejects.

**GIF detection patterns (`isGifUrl`):**
- URL path ends with `.gif`
- URL matches `media.tenor.com`, `static.klipy.com`, `media*.giphy.com` or `i.giphy.com`

---

## 11. Client-Side: Image Cropping

### `cropImage.ts:cropImage(imageSrc, pixelCrop, outputType?, options?)`

Used by profile image editors (avatar/banner crop dialogs, integrated with `react-easy-crop`).

**Parameters:**

| Param | Type | Default | Description |
|-------|------|---------|-------------|
| `imageSrc` | `string` | required | Image URL or data URI |
| `pixelCrop` | `PixelCrop` | required | `{ x, y, width, height }` in pixels |
| `outputType` | `string` | `'image/webp'` | MIME type for output |
| `options.maxDimension` | `number?` | none | Max width/height (downscale if exceeded) |
| `options.quality` | `number?` | `0.85` | Compression quality (0-1) |
| `options.outputType` | `string?` | uses `outputType` param | Overrides the positional param |

**Pipeline:**

```
1. Load image with crossOrigin='anonymous'
2. Draw crop region at original size onto canvas
3. If maxDimension set and crop exceeds it:
   - Scale uniformly: scale = maxDimension / max(width, height)
   - Draw scaled onto second canvas
4. Export via canvas.toBlob(finalType, quality)
5. WebP fallback: if toBlob returns null for WebP, retry as PNG (old Safari compatibility)
```

Returns a `Blob` (Promise).

### `PixelCrop` Interface

```typescript
interface PixelCrop {
  x: number;      // Left offset in source image pixels
  y: number;      // Top offset in source image pixels
  width: number;  // Crop width in pixels
  height: number; // Crop height in pixels
}
```

---

## 12. Native Public Asset URLs

### `assetUrls.ts`

Resolves public uploads without identity projection or peer clients:

| Function | Purpose |
|----------|---------|
| `stripUploadPrefix(filename)` | Strips `/api/uploads/` prefix from filename; no-op for bare filenames and absolute URLs |
| `uploadUrl(filename)` | Uses the primary API upload path; public HTTP(S) URLs pass through without a bearer |

Server-side mutators separately require safe local filenames, current upload
ownership and no conflicting native references before resizing/claiming an asset.

---

## 13. Download Pipeline

`transferStore.startDownload(url, opts)` is the single client-side entry point for saving any file (right-click Save Image / Save Video / Save Audio, the file-card download button, and the `ImagePreview` toolbar). The store branches on capability:

### Path 1: FS Access (Chrome/Edge with `showSaveFilePicker`)

1. Prompt the user via `showSaveFilePicker`. Persist the returned handle to IndexedDB.
2. Open a writable; stream `fetch` body to disk; update progress per chunk.
3. **Pause:** `controller.abort()` and close the writable. **Resume:** re-permission the handle, query the existing file size, restart `fetch` with `Range: bytes=<size>-`.
4. Reload survival: the handle persists in IDB and the partial bytes are already on disk -- resume picks up where the previous tab left off.

### Path 2: Blob fallback (Safari/Firefox/paste-no-handle)

1. `fetch` accumulates body to in-memory chunks.
2. On completion: `URL.createObjectURL` + temporary anchor click + `URL.revokeObjectURL`.
3. Pause is unsupported (the tray button is disabled with a tooltip). Reload discards the in-memory blob with a one-time toast.

### Triggers

| Source file | Site |
|-------------|------|
| `packages/web/src/utils/imageActions.ts` | `saveImage()` -- right-click Save Image, `ImagePreview` toolbar |
| `packages/web/src/components/chat/messageMenuItems.tsx` | Save Video / Save Audio menu entries |
| `packages/web/src/components/chat/AttachmentRenderer.tsx` | File-card download button |

---

## 14. Personal Stickers

Each native account keeps stickers it can send or use as reactions. Stickers travel as text, not attachments; no new message, reaction or WebSocket field is needed.

### Token

A sticker is the whole content of a message, or the whole `emoji` of a reaction, written as

```
sticker:<origin>/api/stickers/assets/<sha256>.webp
```

`<origin>` is the asset server's `getPublicOrigin()` (`PUBLIC_ORIGIN`, else `https://DOMAIN`). Shared `stickerUrl` accepts exactly one canonical HTTP(S) URL with that path and no credentials/query/fragment; `stickerIdOf` returns its hash. Other content, including embedded tokens, stays ordinary text. Tokens retain their written origin when the configured public address changes.

The client reads `isStickerMessage` and `messageTextForPreview` from `utils/stickerMessages.ts`. The timeline row draws the image (`StickerMessage`) and draws no embeds for it. Every one-line surface (DM sidebar preview, desktop notification body, reply quote, search result) shows the localized word "Sticker". A sticker message has no Edit action, is skipped by the Up key, and hides Copy Text. A reaction pill draws the image at 28 px and its hover card at full width above the reactor names.

### Upload and collection

`POST /api/stickers` takes `{ name, image }`, the image as canonical base64 inside the JSON body of the authenticated API client (not tus: stickers are small and are stored once per content hash). The route:

1. validates/trim names with `normalizeStickerName`: blank/invisible, over 100 characters, line/control/bidi characters give `sticker_name_invalid` / `details.max`; then enforces 30 uploads per native account per minute (`429 rate_limited`) and the 200-item collection cap (`409 sticker_collection_full`, `MAX_PERSONAL_STICKERS`);
2. decodes the bytes with sharp: at most `instance_settings.maxStickerSizeBytes` in (default 5 MiB, `MAX_STICKER_SIZE`; more is `413`), at most 67,108,864 decoded pixels across all frames (`400 sticker_pixel_limit_exceeded`), PNG, JPEG, WebP or GIF only (SVG and anything else is `400 sticker_invalid_image` with `details.max`, the limit in MB);
3. re-encodes to WebP, keeping animation and frame delays, fitting every frame into 512 x 512 without enlarging, and refuses a result larger than the same limit. Metadata and any bytes outside the image are dropped;
4. names the asset by the SHA-256 of the encoded bytes, writes (or makes fresh again) its `sticker_assets` row, writes the file to a temporary name and renames it into place, writes a preview beside it (`<sha256>_preview.webp`, at most 128 px, quality 65; a failure here is logged only), then adds the collection entry.

`POST /api/stickers/:id/collect` takes `{ token, name }` and adds an existing local asset: the token must be exactly this instance's token for that id (`400 sticker_not_local` otherwise) and the asset must exist (`404 sticker_not_found`). The client sends a localized default name. Collecting is idempotent: an entry already in the collection is returned unchanged, even when the collection is full. `PATCH /api/stickers/:id` takes `{ name }` and renames only the caller's entry (`404 sticker_not_found` when the caller has none for that id); another account's entry for the same asset keeps its own name, and messages and reactions are unaffected because they carry the token, not the name. Collect and rename apply the same name rule as upload. `DELETE /api/stickers/:id` removes only the caller's entry; the asset stays for messages and reactions that use it. No WebSocket event follows any of these; the picker reads the collection each time it opens.

The picker renames and removes entries only in its Manage mode, so picking a sticker never changes one. Rename replaces the grid with a form, the way the upload form does, rather than a dialog over it: the picker sits in a popover or sheet that closes on an outside click, so a portaled dialog would close the picker that owns it, and the desktop context menu draws under those popovers, so tiles have no right-click menu. In every picker host (composer popover, reaction popover, phone sheet), Escape closes an open rename or upload form first and puts focus back on the tile or the upload button; the next Escape closes the picker (`components/chat/pickerEscape.tsx`). A search box above the grid (shown once the collection has an entry) keeps the entries whose name contains the trimmed query, ignoring case (`filterStickers`). Tabs under the grid switch between the collection, favorites, private albums, the albums of the user's spaces and installed packs, and a button there opens the Sticker Store (`StickerStoreModal`). A private album holds 30 stickers, a space album 50 and a store pack 100.

The upload form takes up to 20 images at once (`MAX_STICKER_BATCH`, fewer when the collection has less room) from the file picker, a drop or a paste. It previews and names them locally and sends nothing until the user confirms. It then uploads them one at a time: each accepted image leaves the form and is added to the picker, each refused one stays with its reason under its name, and the batch stops at the first refusal every later image would meet (`rate_limited`, `sticker_collection_full`). Nothing is rolled back.

Collecting is in the context menu ("Add to my stickers") of a sticker message, a local image attachment and a sticker reaction pill; the pill opens the same image menu (`buildImageMenuItems`) instead of the message menu. A sticker token is first collected by reference (`POST /api/stickers/:id/collect`). When the home instance answers `sticker_not_local`, the browser reads the image from the canonical asset URL in the token (the address it already draws the sticker from) without cookies and past the HTTP cache, requires an `image/webp` answer of at most 5 MiB, and uploads it like a picked file; the home instance re-encodes it and stores its own copy under a new hash, so saving the same sticker again returns the existing entry. An unreachable instance, a missing CORS answer or a non-WebP answer shows "The image could not be loaded"; a home refusal shows its coded text. A local image attachment (`/api/uploads/...` on the page's own origin) is read from its original URL, capped at 5 MiB while streaming, and uploaded the same way. The server never fetches a URL a client names.

### Serving

`GET /api/stickers/assets/:sha256.webp` is public, like `/api/uploads/:filename`: anyone holding the link can read the image. It answers `404 sticker_not_found` for a malformed name, an unknown id, or a row whose file is missing, and otherwise sends the file (with `?preview` or `?thumb`, the preview, generated on demand when it is missing) with `Cache-Control: public, max-age=31536000, immutable`, `Content-Type: image/webp`, `X-Content-Type-Options: nosniff`, `Content-Security-Policy: default-src 'none'; style-src 'unsafe-inline'; img-src 'self'` and `X-Frame-Options: DENY`. The collection routes need a JWT and only ever read or change the caller's own entries.

### Storage and cleanup

Files live in `UPLOAD_DIR/stickers/<sha256>.webp`. The attachment phases of the janitor read only the top level of `UPLOAD_DIR`, and the storage stats do not count this directory. Back it up with the rest of the upload directory.

Phase 4 of `cleanupStorage` (`cleanupUnusedStickerAssets`) removes an asset when no collection entry, pack item, pack cover, channel message, DM message, channel reaction or DM reaction on this instance names it and its `created_at` is more than 24 hours old; its preview goes with it. The upload sets `created_at` to the upload time before it writes the file, also for bytes that already have a row, so a file being uploaded is never inside the cleanup's reach; the cleanup runs synchronously from its reference scan to its last delete. Temporary files older than an hour are removed too.

### Public sticker URLs

Native messages/reactions keep the sticker token. Browsers load its public asset
URL without another authenticated server session. The janitor counts native
collection/message/reaction references on this server. Adding an external sticker
to the native collection uses the existing bounded upload/validation flow.

---

## 15. Game Icons

The activity a game reports can carry an icon, and that icon comes from the player's own machine: the desktop client extracts it locally (Steam's `appcache/librarycache`, Flatpak's exported hicolor icons, GOG's `support/icon.png`, an AppImage mount's `.DirIcon`, `.desktop` entries and their theme icons — `packages/desktop/src/gameIcons.ts`) and the renderer uploads it to the user's own instance. No external art service is contacted: the protocol's Discord asset keys are dropped at normalization rather than resolved against a third-party CDN.

`POST /api/game-icons` takes `{ image }`, canonical base64 in the JSON body of the authenticated API client, and mirrors the sticker route's shape:

1. more than 10 uploads per account per minute are refused (`429 rate_limited`), as is a full set (`409 game_icon_collection_full`, 25,600 distinct icons per account, `MAX_GAME_ICONS_PER_USER`);
2. sharp decodes at most 512 KiB (`MAX_GAME_ICON_BYTES`) of PNG, JPEG or WebP and re-encodes to a still WebP fitting 256 x 256 without enlarging (`game_icon_invalid_image` otherwise);
3. the asset is stored content-addressed (`game-icons/<sha256>.webp` under the upload directory, written atomically), the row upserted in `game_icon_assets`, and the account's entry recorded in `game_icons`. The same bytes from another machine or account deduplicate to the same file;
4. the response is `{ id, url }` with the absolute instance URL (`/api/game-icons/assets/<sha256>.webp`), which the renderer attaches to the activity's `assets.largeImage` and caches by game name (`localStorage`), so one upload serves every later activity for that game.

`GET /api/game-icons/assets/<id>.webp` is public with sticker-style sandbox headers, immutable caching and `default-src 'none'`. **Retention:** `game_icons.created_at` is last upload time; identical bytes renew the account's claim. Janitor phase 5 (`cleanupGameIconAssets`) expires claims after a year, then unclaimed assets older than the 24h grace (asset rows precede file/claim writes), files without asset rows and stale `.tmp` files; dry-run is honored. Desktop refreshes played icons after 30 days via `backspace_game_icons_seen`; missing old caches count as due. An expired displayed icon remains missing until its owner plays again. Account deletion removes claims, with assets retired by the janitor; there is no removal route. Per-account limits remain 25,600 icons and 10 uploads/minute; an aggregate byte budget is open work.
