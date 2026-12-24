# Admin & Instance Configuration System

## Standalone administration conversion

Administration covers one server and its own accounts. Registration holds the
local signup gate, the space-creation gate and the invite-link manager. Users
holds search/role/date/sort/deleted filters, pagination, promote/demote, password
reset and deletion. IDs and retained `@` handles are not interpreted as remote
identities. User listing/mutations and temporary-password display are
session-owned; stale results cannot enter a replacement session.

Source files:
- `packages/server/src/routes/admin.ts` -- User management, storage management endpoints
- `packages/server/src/routes/adminUpdates.ts` -- Instance version and update-status endpoint
- `packages/server/src/routes/games.ts` -- Instance game plugin management endpoints (`/api/admin/games*`)
- `packages/server/src/utils/releaseCheck.ts` -- Lazy, cached, fail-soft latest-release lookup
- `packages/server/src/routes/instance.ts` -- Public instance info endpoint
- `packages/server/src/routes/settings.ts` -- Instance settings and streaming limits endpoints
- `packages/server/src/utils/auth.ts` -- `requireAdmin` middleware
- `packages/server/src/utils/userDeletion.ts` -- `tombstoneUser()` deletion logic
- `packages/server/src/utils/storageJanitor.ts` -- Storage stats, orphan detection, cleanup
- `packages/server/src/utils/diskPressure.ts` -- Automatic cleanup when the disk is nearly full
- `packages/web/src/stores/settingsStore.ts` -- Zustand store for instance/streaming settings
- `packages/web/src/components/modals/instanceSettingsPanels/GeneralPanel.tsx` -- General settings UI
- `packages/web/src/components/modals/instanceSettingsPanels/RegistrationPanel.tsx` -- Registration toggles + invite-link CRUD UI
- `packages/web/src/components/modals/instanceSettingsPanels/StoragePanel.tsx` -- Storage management UI
- `packages/web/src/components/modals/instanceSettingsPanels/DiskCleanupSection.tsx` -- Automatic cleanup settings, shown in the Storage panel
- `packages/web/src/components/modals/instanceSettingsPanels/StreamingPanel.tsx` -- Streaming config UI
- `packages/web/src/components/modals/instanceSettingsPanels/UsersPanel.tsx` -- User management UI
- `packages/web/src/components/modals/instanceSettingsPanels/UpdatesPanel.tsx` -- Instance version and update guidance UI
- `packages/web/src/components/modals/instanceSettingsPanels/GamesPanel.tsx` -- Game plugin installation, update, and removal UI
- `packages/server/src/routes/invites.ts` -- Admin invite-link CRUD endpoints
- `packages/server/src/utils/inviteService.ts` -- Token generation, derived status, atomic redemption transaction
- `packages/shared/src/types.ts` -- Shared type interfaces
- `packages/shared/src/constants.ts` -- Streaming constants (resolutions, framerates, bitrate matrix)

---

## Authentication & Authorization

All admin endpoints use two Fastify preHandlers chained in order:

1. **`authenticate`** -- Verifies JWT from `Authorization: Bearer <token>` header, sets `request.userId`
2. **`requireAdmin`** -- Queries `users` table, verifies `isAdmin === 1`. Returns 403 if not admin.

```
auth.ts:requireAdmin()
  → db.select().from(users).where(id = request.userId)
  → if !caller || caller.isAdmin !== 1 → 403 "Only instance admins can perform this action"
```

The instance info endpoint (`GET /api/instance/info`) is fully public with no auth.
The streaming limits read endpoint (`GET /api/settings/streaming`) requires only `authenticate` (any logged-in user).

---

## Instance Settings Table

Singleton row in `instance_settings` (id=1). See [database.md](database.md) for full schema.

Settings are split into two API surfaces:

| Setting Group | Read Endpoint | Write Endpoint |
|---------------|--------------|----------------|
| General/Admin | `GET /api/settings/instance` (admin) | `PATCH /api/settings/instance` (admin) |
| Streaming | `GET /api/settings/streaming` (auth) | `PATCH /api/settings/streaming` (admin) |
| Public info | `GET /api/instance/info` (public) | N/A (derived from settings) |
| Update status | `GET /api/admin/instance/update-status` (admin) | N/A (read-only by design, see below) |

### General Settings Schema (InstanceAdminSettings)

| Field | Type | DB Column | Validation | Notes |
|-------|------|-----------|------------|-------|
| instanceName | string | instanceName | 1-32 chars, trimmed | A new database starts with `'Veyvox'` |
| registrationOpen | boolean | registrationOpen | coerced to boolean | Local-account registration. DB null = use env `REGISTRATION_OPEN` (default true) |
| spaceCreationOpen | boolean | spaceCreationOpen | boolean | Whether non-admin users can create new spaces on this instance. NOT NULL DEFAULT 1. Instance admins (`isAdmin = 1`) are exempt |
| gifApiKey | string? | gifApiKey | string or empty to clear | Klipy key. Returned masked as `****{last4}` for security |
| gifEnabled | boolean? | (derived) | -- | Read-only; true when gifApiKey is set |
| giphyApiKey | string? | giphyApiKey | string or empty to clear | GIPHY key. Masked here, but members receive it through `GET /gif/enabled` (see [api.md](api.md)) |
| giphyEnabled | boolean? | (derived) | -- | Read-only; true when giphyApiKey is set |
| maxUploadSizeMb | number | maxUploadSizeBytes | positive integer (>=1 MB), upper bound is JS safe-integer ceiling (~8 EB) — effectively unlimited | Operator-set; no application cap. Stored as bytes; converted on read/write. DB null = use env `MAX_UPLOAD_SIZE` (default 100MB) |
| maxStickerSizeMb | number | maxStickerSizeBytes | positive integer (>=1 MB), same upper bound | DB null = use env `MAX_STICKER_SIZE` (default 5MB) |
| diskCleanupEnabled | boolean | diskCleanupEnabled | boolean | Default off |
| diskCleanupThresholdPercent | number | diskCleanupThresholdPercent | integer 50-99 | Default 90 |
| diskCleanupTargetPercent | number | diskCleanupTargetPercent | integer from 10 to threshold - 5 | Default 80 |
| diskCleanupMinAgeDays | number | diskCleanupMinAgeDays | integer 1-3650 | Default 30 |

A PATCH that changes `spaceCreationOpen` broadcasts `instance_settings_updated` to every connected client.

### Streaming Settings Schema (InstanceStreamingLimits)

| Field | Type | DB Column | Validation | Default |
|-------|------|-----------|------------|---------|
| maxBitrateKbps | number | maxBitrateKbps | 500-1000000 | 20000 |
| minBitrateKbps | number | minBitrateKbps | 100-1000000, must be < max | 500 |
| bitrateStepKbps | number | bitrateStepKbps | 50-5000 | 500 |
| allowedResolutions | (number\|'native')[] | allowedResolutions | Non-empty, values from STANDARD_RESOLUTIONS or 'native' | [540,720,1080] |
| allowedFramerates | number[] | allowedFramerates | Non-empty, values from STANDARD_FRAMERATES | [30,45,60] |
| maxResolution | number | maxResolution | Must be in STANDARD_RESOLUTIONS | 1080 |
| maxFramerate | number | maxFramerate | Must be in STANDARD_FRAMERATES | 60 |
| bitrateMatrixOverrides | Record<string,number>\|null | bitrateMatrixOverrides | Keys: `{res}_{fps}`, values: 1-1000000 | null |
| allowCustomBitrate | boolean | allowCustomBitrate | boolean | true |
| camera | CameraStreamingLimits | `camera*` columns | see below | see below |

`camera` holds the webcam policy: `mode` (`fixed` or `user-choice`, default `fixed`), `defaultResolution` (720), `defaultFramerate` (30), `defaultBitrateKbps` (2000), `allowedResolutions` ([540,720,1080]), `allowedFramerates` ([30,60]), `minBitrateKbps` (300), `maxBitrateKbps` (4000) and `allowCustomBitrate` (true). Bitrates must be 100-1000000, and the defaults must be among the allowed values.

**Streaming constants** (`packages/shared/src/constants.ts`):
```
STANDARD_RESOLUTIONS = [540, 720, 1080, 1440, 2160]
STANDARD_FRAMERATES  = [30, 45, 60, 75, 90, 120]
HIGH_END_RESOLUTION_THRESHOLD = 1440
HIGH_END_FRAMERATE_THRESHOLD  = 75
```

**Default bitrate matrix** (kbps, VP9 screen share):
```
      30    45    60    75    90    120
540   1500  2000  2500  2800  3200  4000
720   3000  3500  4000  4500  5000  6000
1080  6000  7000  8000  9000  10000 12000
1440  10000 12000 14000 16000 18000 22000
2160  20000 24000 28000 32000 38000 45000
```

See [voice.md](voice.md) for enforcement at the WebRTC encoding boundary. A screen share obeys the selected server's limits without changing the user's saved preferences.

---

## Serialization Details

### Resolution/Framerate Storage

Stored as CSV strings in DB, parsed on read:

```
settings.ts:rowToLimits()
  allowedResolutions: row.allowedResolutions.split(',')
    → .map(s => s === 'native' ? 'native' : Number(s))
    → .filter(v => v === 'native' || STANDARD_RESOLUTIONS.includes(v))

  allowedFramerates: row.allowedFramerates.split(',')
    → .map(Number)
    → .filter(n => STANDARD_FRAMERATES.includes(n))
```

On write, numbers sorted ascending with 'native' always last:

```
settings.ts:PATCH /api/settings/streaming
  nums = allowedResolutions.filter(r => r !== 'native').sort(asc)
  updateData.allowedResolutions = [...nums, ...(hasNative ? ['native'] : [])].join(',')
```

### Bitrate Matrix Overrides

Stored as JSON string in DB. Sparse representation: only cells differing from defaults.

```
settings.ts:rowToLimits()
  raw = row.bitrateMatrixOverrides (string|null)
  → JSON.parse → validate is non-null non-array object → return if non-empty, else null
```

Valid keys: `{resolution}_{framerate}` (e.g., `"1080_60"`). Validated against all combinations of STANDARD_RESOLUTIONS x STANDARD_FRAMERATES.

### GIF API Key Masking

`GET /api/settings/instance` never returns `gifApiKey` (Klipy) or `giphyApiKey` in full:

```
settings.ts:GET /api/settings/instance
  gifApiKey: maskKey(row.gifApiKey)       // `****{last4}`, or undefined when unset
  giphyApiKey: maskKey(row.giphyApiKey)
```

On PATCH, if the client sends back a value starting with `****`, it is ignored (prevents overwriting the real key with the mask). Empty string clears the key.

The Klipy key stays on the server. The GIPHY key does not: GIPHY only allows calls from the client, so every signed-in member receives it. The settings panel says so.

---

## API Endpoints

### Public Instance Info

```
GET /api/instance/info
```

No authentication. Returns:

```typescript
{
  name: string;        // instanceSettings.instanceName ?? 'Veyvox'
  version: string;     // config.version, read from packages/server/package.json
  registrationOpen: boolean;  // DB setting overrides env if non-null
  spaceCreationOpen: boolean;
  maxStickerSizeMb: number;
  sourceCodeUrl: string;      // AGPL § 13; config.sourceCodeUrl (env BACKSPACE_SOURCE_URL)
  commit: string | null;      // AGPL § 13; config.commit (env BACKSPACE_COMMIT, build-injected)
}
```

Registration resolution order: `instance_settings.registrationOpen` (if not null) > `config.registrationOpen` (from `REGISTRATION_OPEN` env, default true).

`sourceCodeUrl` / `commit` implement the **AGPL-3.0 § 13 network-use source offer**. The source defaults to `https://github.com/bernardokcosta/veyvox`; further forks MUST override `BACKSPACE_SOURCE_URL` so network users can obtain the running source. `deploy.sh` injects `BACKSPACE_COMMIT` from the checked-out Git SHA via the Docker build argument/environment; it is null in local dev. These deployment facts are public on the unauthenticated endpoint, not admin-editable settings.

### General Instance Settings

```
GET  /api/settings/instance    — admin only → InstanceAdminSettings
PATCH /api/settings/instance   — admin only → InstanceAdminSettings
```

See field table above for validation rules. Unknown PATCH keys are ignored.

### Streaming Settings

```
GET   /api/settings/streaming   — any authenticated user → InstanceStreamingLimits
PATCH /api/settings/streaming   — admin only → InstanceStreamingLimits
```

**Cross-field validation** on PATCH:
- `minBitrateKbps` must be strictly less than `maxBitrateKbps` (checked against effective values after merge with current DB row).

### Storage Management

All admin-only.

```
GET  /api/admin/storage/stats         → StorageStats
GET  /api/admin/storage/orphans       → { orphans: OrphanedFile[] }
POST /api/admin/storage/cleanup       { dryRun?: boolean } → CleanupResult
POST /api/admin/storage/cleanup-media { maxAgeDays: number, dryRun?: boolean } → CleanupResult
POST /api/admin/storage/cleanup-tus   { maxAgeHours?: number = 1, dryRun?: boolean = false } → CleanupResult
GET  /api/admin/storage/disk          → DiskPressureStatus
POST /api/admin/storage/disk/sweep    → { run: DiskPressureRun | null, status: DiskPressureStatus }
```

The `cleanup-tus` route walks `.tus/`, deleting (or counting, if `dryRun`) any entry whose mtime is older than `maxAgeHours`. No DB rows are touched — `.tus/` is filesystem-only — so `deletedAttachmentRecords` in the response is always `0`. See `docs/systems/uploads.md` §Janitor for the full lifecycle (immediate-DELETE on cancel/discard, automatic 24 h `cleanupTusUploads`, 48 h defensive `cleanupTusStragglers`, and this admin-driven sweep).

`disk` reports the disk usage, the saved automatic-cleanup settings and the last sweep. `disk/sweep` runs the check now: `409 disk_cleanup_disabled` while the feature is off, `run: null` when the disk is under the threshold. See `docs/systems/uploads.md`, "Disk-pressure cleanup".

**StorageStats shape:**
```typescript
{
  totalFiles: number;
  totalSize: number;           // bytes
  referencedFiles: number;
  referencedSize: number;      // bytes
  orphanedFiles: number;       // Files on disk not referenced by DB
  orphanedSize: number;
  unlinkedAttachments: number; // Attachment records with no message
  unlinkedSize: number;
  danglingAttachments: number; // Attachment records pointing to deleted messages
  danglingSize: number;
  staleTusSessions: number;    // .tus/ payload + sidecar files with mtime > 1 h old
  staleTusSize: number;        // Total bytes of those stale tus entries
  breakdown: { type: string; count: number; size: number }[];
}
```

`staleTusSessions` / `staleTusSize` use a **fixed 1 h display threshold** (active uploads write chunks frequently; a 1 h+ gap means the user walked away). This is distinct from the `maxAgeHours` body parameter on `cleanup-tus`, which is configurable per request.

**CleanupResult shape:**
```typescript
{
  dryRun: boolean;
  deletedFiles: number;
  freedBytes: number;
  deletedAttachmentRecords: number;
  errors: string[];
}
```

Storage functions (`getStorageStats`, `getOrphanedFiles`, `cleanupStorage`, `cleanupOldMedia`, `cleanupStaleTusSessions`, `getStaleTusInfo`) are implemented in `utils/storageJanitor.ts`. Tus-specific lifecycle details live in `docs/systems/uploads.md` §Janitor.

**Cleanup flow (UI):**
1. Admin clicks "Preview Cleanup" -- calls `cleanupStorage(dryRun=true)` or `cleanupOldMedia(days, dryRun=true)`
2. Preview result shown with count/size
3. "Clean Up Now" / "Delete Now" button enabled only after preview completes
4. Live cleanup calls same endpoint with `dryRun=false`
5. Stats refreshed after live cleanup

**Media cleanup validation:** `maxAgeDays` must be a number >= 1. Returns 400 otherwise.

### Instance Updates

Admin-only, read-only.

```
GET /api/admin/instance/update-status[?refresh=true] → InstanceUpdateStatus
```

```typescript
interface InstanceUpdateStatus {
  current: { version: string; commit: string | null };
  latest: { version: string; url: string; publishedAt: string } | null;
  state: 'up-to-date' | 'update-available' | 'unknown';
  checkedAt: number | null;
  checkEnabled: boolean;
  reason: 'disabled' | 'unreachable' | 'rate-limited' | 'unparseable' | null;
  channel: 'prebuilt' | 'source' | 'unknown';
}
```

**There is no background poller on the server.** The GitHub lookup runs only
when a signed-in admin's client asks for the update status: once when their home
WebSocket reports an admin session, on a six-hourly refresh while that session
lives, and on an explicit "Check again". An instance nobody administers never
contacts github.com, and the request still carries nothing that identifies the
instance. The trigger moved off the Updates panel when the update dot was added,
because a dot that only appears after you open the panel tells you nothing.

The six-hour success cache bounds a healthy instance to roughly four outbound
requests a day. Failures are cached for a tenth of that, so an instance with
blocked or rate-limited egress can attempt around forty a day; the fix, if it
ever matters, is a longer failure TTL rather than a narrower trigger.

`releaseCheck.ts` details:

- The URL is the compile-time constant
  `https://api.github.com/repos/bernardokcosta/veyvox/releases/latest`. It is never
  derived from user input, so the SSRF policy in [embeds.md](embeds.md) does not
  apply.
- `User-Agent: Backspace-Fork`. GitHub requires one. The running version is
  deliberately omitted so the request carries nothing identifying the instance
  beyond the IP any outbound request would expose, and so GitHub's logs do not
  become a version census of every deployment.
- 5s timeout, `redirect: 'error'`, 512 KB response cap.
- Successes cached 6h; failures cached for a tenth of that, so a transient
  outage clears without hammering a rate-limited endpoint.
- Concurrent requests are coalesced into one outbound call.
- Every failure is soft: `state: 'unknown'` plus a `reason`. An operator with no
  outbound internet still gets a panel that reports what they are running.
- Drafts and prereleases are skipped. An `html_url` that is not on github.com is
  replaced with a constructed one rather than rendered as a link.
- `state` is `unknown` rather than a guess whenever either version fails to
  parse as `major.minor.patch`. Running *ahead* of the latest release reports
  `up-to-date`, so a maintainer on an unreleased build is not told to downgrade.

**`BACKSPACE_UPDATE_CHECK=false`** disables the lookup outright. The endpoint
then returns `checkEnabled: false, reason: 'disabled'` without opening a socket,
and `?refresh=true` cannot override it.

**`BACKSPACE_INSTALL_CHANNEL`** (`prebuilt` | `source`) is written to `.env` by
`install.sh` after its pull-or-build decision resolves, so a fallback-to-build is
recorded truthfully. Absent on older installs, which report `unknown`; the panel
then shows both sets of manual commands rather than guessing. `./update.sh` reads
the same value.

#### Why there is no endpoint that performs the update

Applying a container update from inside the container requires mounting
`/var/run/docker.sock`, which grants the container root on the host. Veyvox
parses user-uploaded media and scrapes user-supplied URLs for embeds, so any
remote-code-execution bug in it would
become host root the moment that socket exists. Trading that for a button is not
a trade worth making. The panel hands the operator an exact, copyable command
instead, and `./update.sh` (see [deployment.md](deployment.md)) is where the
effort went.

---

### User Management

All admin-only.

```
GET    /api/admin/users              → AdminUserListResponse
PATCH  /api/admin/users/:id/role     { isAdmin: boolean } → AdminUser
POST   /api/admin/users/:id/reset-password → AdminResetPasswordResponse
DELETE /api/admin/users/:id          → { success: boolean }
```

---

## User List: Filters, Search, Sort, Pagination

### Query Parameters

| Param | Type | Default | Description |
|-------|------|---------|-------------|
| q | string | '' | Fuzzy search on username and displayName (SQL LIKE `%q%`) |
| page | number | 1 | Page number, min 1 |
| pageSize | number | 50 | Results per page, clamped to 1-100 |
| showDeleted | 'true' | false | Include tombstoned users |
| role | string | -- | `'admin'`, `'non-admin'` or `'bot'` |
| joinedAfter | date string | -- | Parsed as `new Date(value).getTime()` |
| joinedBefore | date string | -- | Parsed as `new Date(value + 'T23:59:59.999Z').getTime()` (inclusive end-of-day) |
| sort | string | 'newest' | One of: `newest`, `oldest`, `az`, `za` |

### Sort Options

| Value | SQL | Description |
|-------|-----|-------------|
| newest | `desc(users.createdAt)` | Most recently created first |
| oldest | `asc(users.createdAt)` | Oldest first |
| az | `asc(users.username)` | Alphabetical A-Z |
| za | `desc(users.username)` | Reverse alphabetical |

### Filter Composition

Filters are combined with AND. When `showDeleted` is false (default), `isDeleted = 0` is always added. Search `q` creates an OR condition across `username LIKE` and `displayName LIKE`.

### AdminUser Shape

```typescript
{
  id: string;
  username: string;
  displayName: string | null;
  avatar: string | null;
  avatarColor: string | null;
  status: string;         // 'online'|'idle'|'dnd'|'offline', defaults to 'offline' if null
  isAdmin: boolean;
  isBot: boolean;
  isDeleted: boolean;
  createdAt: number;      // epoch ms
}
```

Produced by `admin.ts:toAdminUser()` -- maps integer DB columns to booleans, coalesces null status.

---

## Admin Actions: Safety Rules

### Promote/Demote Admin (PATCH /api/admin/users/:id/role)

```
Request: { isAdmin: boolean }
```

**Safety checks:**
1. `isAdmin` must be a boolean (400)
2. Target user must exist (404)
3. Target must not be deleted (400)
4. **Demote**: if target is currently admin, count all non-deleted admins. If count <= 1, reject (400 "Cannot demote the last admin")

**Side effects on success:**
- Updates `users.isAdmin` to 1 or 0
- Sends `user_updated` WebSocket event to target user via `connectionManager.sendToUser()` so their UI reflects the change immediately
- When the flag changed: an instance admin holds every permission in every space, so the target is sent `space_access_changed` once for each space they belong to on this instance (`connectionManager.announceUserAccessChange`, with that space's `space_voice_state`), and voice permissions are re-checked in each. Their client refetches each space's detail, which carries role bits only while they hold `MANAGE_ROLES` (permissions.md, "Who receives role and override data"). No other member is sent anything.

### Reset Password (POST /api/admin/users/:id/reset-password)

**Safety checks:**
1. Target must exist (404)
2. Target must not be deleted (400)

**Process:**
1. Generate 12 random bytes, encode as `base64url` -- this is the temporary password
2. Hash with bcrypt via `hashPassword()`
3. Update `users.passwordHash` and `users.passwordChangedAt = Date.now()`
4. Delete the target's push subscriptions (`deletePushSubscriptionsOf`)
5. Force-disconnect all of target's WebSocket sessions via `connectionManager.forceDisconnectUser()`
6. Return `{ temporaryPassword }` in response

The `passwordChangedAt` update ensures all existing JWTs for the user are invalidated (tokens issued before this timestamp are rejected by the auth middleware).

The temporary password is shown exactly once in the admin UI -- the UsersPanel displays it inline below the user row with a copy button and a "Shown once" warning.

### Delete User (DELETE /api/admin/users/:id)

**Safety checks:**
1. Cannot delete yourself (400 "Use account settings to delete your own account")
2. Target must exist (404)
3. Target must not be already deleted (400)
4. Target must not own any spaces (400 "User owns spaces -- transfer ownership first", response includes `ownedSpaces` array with id/name)

**Process:**
1. Call `tombstoneUser(targetId)` -- returns list of files to delete (avatar, banner)
   - Tombstone sets `isDeleted=1`, clears personal data, removes from spaces/friends/group DMs/reactions/read-states/folders in a transaction; 1-on-1 DM membership is kept
   - Transfers group DM ownership to next member
   - Deletes the bots the user owned
2. Delete returned files from disk via `deleteUnreferencedUploadFiles()`
3. Send `member_left` to each space the user was in, and `user_updated` (deleted-user data) to co-members, DM partners and friends
4. Force-disconnect all WebSocket sessions
5. Return `{ success: true }`

---

## Frontend Architecture

### Settings Store (settingsStore.ts)

Zustand store managing two data objects and the instance update status (`updateStatus`, with the per-user acknowledgements behind the dot and toast):

| State | Type | Fetched Via | Updated Via |
|-------|------|-------------|-------------|
| streamingLimits | InstanceStreamingLimits \| null | `fetchStreamingLimits()` | `updateStreamingLimits()` |
| instanceSettings | InstanceAdminSettings \| null | `fetchInstanceSettings()` | `updateInstanceSettings()` |
| isAdmin | boolean | Set externally via `setIsAdmin()` | -- |
| gifEnabled | boolean | `fetchGifEnabled()`, also after a GIF key is saved | -- |
| gifProviders | GifProvider[] | `fetchGifEnabled()` | -- |
| giphyApiKey | string \| null | `fetchGifEnabled()` | -- |

**A failed fetch leaves `streamingLimits` null.** `fetchStreamingLimits()` logs
and keeps an unknown policy unknown; `StreamingPanel` must not save invented
limits over the instance's real configuration. Screen-share setup uses numeric
defaults only at read time through `getStreamingLimits()`.

`DEFAULT_STREAMING_LIMITS` is the read-time fallback inside `getStreamingLimits()`:
```typescript
{
  maxBitrateKbps: 20000,
  minBitrateKbps: 500,
  bitrateStepKbps: 500,
  allowedResolutions: [540, 720, 1080],
  allowedFramerates: [30, 45, 60],
  maxResolution: 1080,
  maxFramerate: 60,
  bitrateMatrixOverrides: null,
  allowCustomBitrate: true,
  camera: DEFAULT_CAMERA_LIMITS,
}
```

Instance-setting saves replace the admin document with the server's answer
and invalidate shared public info. They do not rewrite streaming limits.

**Exported helper:** `getStreamingLimits()` returns current limits or defaults -- used by screen-share, camera and voice code outside React. It is the one place a default may stand in: a screen share has to pick a bitrate whatever the server said. Anything that states a fact to the user, or offers to change one, reads `streamingLimits` and treats null as unknown.

**Who fetches it:** the WS ready handler for every session (`useWebSocket.ts`), and `StreamingPanel` for itself when it opens. `InstancePanel` and `MobileInstancePanel` do not pre-fetch it: the panel is the only reader of this document inside the instance-settings tree, and a parent's fetch cannot report its outcome to the panel that needs it.

### Admin UI Panels

All panels live under `packages/web/src/components/modals/instanceSettingsPanels/`. Each operates as a controlled form with a local `draft` state, detecting changes against the store's server-synced values. Unsaved changes show a sticky glass-bubble save/reset bar at the bottom.

#### UpdatesPanel

Shows the running version, commit, and install channel; whether a newer release
exists, with its date and a link to the notes; and the exact command to run.
Ignores nothing and hides nothing: when the lookup could not be made it says so
and still reports what is running, distinguishing "turned off", "rate-limited",
and "could not reach GitHub", because those call for different responses.

The command block is `select-all`-friendly with a copy button. A disclosure,
"I do not have update.sh", expands to `git pull` plus the raw compose commands
for the relevant channel. That disclosure is necessary because `update.sh` ships
from 1.0.5 onward, so an operator on 1.0.4 does not have it yet.

Registered as the `updates` sub-tab in `InstancePanel.tsx`, and as
`settings-instance-updates` in `MobileShell.tsx` / `MobileInstancePanel.tsx`.

**The dot.** When a release is available, an amber dot appears on the settings
gear, on the Instance nav item, on the Updates sub-tab, and through the mobile
chain (bottom-nav "You" tab, the You-screen gear, the Instance row, the Updates
row). It is derived by `useInstanceUpdateBadge()` from the status the store
holds, and is cleared for that version when the admin opens this panel. An admin
is also toasted once per version, with an action that opens this panel. Both
acknowledgements live in `localStorage` per user id
(`packages/web/src/utils/updateAck.ts`), so they are per browser: a release
re-arms both, and clearing site data brings them back.

#### GeneralPanel

Manages: instance name and GIF API key.

- Instance name input: max 32 chars, enforced client-side via `slice(0, 32)`
- Name/GIF drafts survive external refreshes.
- GIF key: password input, separate dirty tracking (`gifKeyDirty`). Only sent on save if modified. "Clear key" button sets empty string.
- Successful saves invalidate the shared public-info cache used by sticker limits.

The registration/space-creation toggles and invite-link manager live in [RegistrationPanel](#registrationpanel).

#### RegistrationPanel

Owns the native signup gate, independent space-creation gate and admin invite-link CRUD surface. Mounted in the instance settings sidebar between **General** and **Streaming**.

**Toggles** (top of panel) — bound to `settingsStore.instanceSettings.registrationOpen` and `.spaceCreationOpen`. Save bar appears when either differs from the synced value:

- **Public registration** (`registrationOpen`) — "Anyone can create a local account from the registration page. When off, only invite links can create new local accounts."
- **Space creation** (`spaceCreationOpen`) — "Users can create new spaces on this instance. When off, only instance admins can create spaces and regular users can only join existing ones."

**Invite Links** (below the toggles) — segmented `[Active] [Archived]` tabs with counts (local component state, default `active`), beside a filter dropdown that sorts each tab and, on the archived one, filters by status. Tab switch refetches via `GET /api/admin/invites?status=...`. A `tabRef` discards stale in-flight fetches when the admin switches tabs mid-load. `[+ Create link]` button opens the Create modal.

**Invite row** — collapsed: status dot, name, a subline (`Uses: 2 / 10` or `2 / ∞`, then the expiry, then the creator on an active row or the relative creation time on an archived one) and, on the archived tab, a status pill. One row is expanded at a time; it shows used (amber at >=80%), expiry or the time the link ended, created, creator, the last six token characters and the last redemption, with the action buttons below.

**Row actions** branch on derived status:
- **Active rows:** `Copy link`, `Edit`, `Revoke` (with a confirmation), `View redemptions`.
- **Archived rows:** `Reinstate`, `Delete permanently`, `View redemptions`.

**Modals:** Create / Edit / Reinstate / Redemptions all use the shared [`Modal`](../../packages/web/src/components/ui/Modal.tsx) component with `mobileStyle="fullscreen"`, portaled to `document.body` (the parent settings dialog uses `glass-modal`'s `backdrop-filter`, which establishes a containing block — portaling escapes it so the child modal renders viewport-relative). On desktop they appear as the standard centered dialog with `max-w-md` (Redemptions: `max-w-lg`); on mobile they slide in fullscreen with the Modal's standard close button + safe-area padding. The decorative lavender/sky icon chip and helper paragraph live inside `children` (Modal's `title` prop renders the heading + close X).

- **Create Invite** — Name (1-64 chars), Max uses (radio: Unlimited / `[N >= 1]`), Expires (preset: `1 hour` / `24 hours` / `7 days` / `30 days` / `Never` / `Custom…`). Defaults: `maxUses: null`, `expiresAt: now + 7 days`. On success the URL is auto-copied to clipboard.
- **Edit Invite** — same shape as Create, pre-filled, with `Keep current` as the default expiry; max uses cannot go below the current uses. Offered on active rows only (Reinstate is the path back for the others).
- **Reinstate — Variant A** (was `revoked`): rotates the token (`tokenRotated: true`). Modal copy: "Reinstating generates a new link with a different URL — the old URL stays inactive." `maxUses` and `expiresAt` must be such that the resulting row derives status `active` (server returns 400 otherwise).
- **Reinstate — Variant B** (was `expired` or `exhausted`): preserves the same token (`tokenRotated: false`). Modal copy: "Reinstating reactivates the same URL — anyone who saved it will be able to use it again." Same bump-to-active validation.
- **Delete confirmation** — uses the existing `ConfirmDialog` with `variant="danger"`, copy: "Delete `<name>` permanently? This cannot be undone. Redemption history for this link will also be removed. If you only want to stop the link from working, use Revoke instead — that preserves the redemption record."

**Redemption viewer** — opens via `View redemptions` action. Shows a `2 of 10 uses` header (or `2 uses`), then one row per redemption: `registrantUsername` (left) + `redeemedAt` formatted (right). When `currentUsername !== registrantUsername` (post-rename) or `isDeleted === true`, the registrant name is annotated `alice (now Anastasia)` / `alice (now Deleted User)` — snapshot stable, live state visible. Rows are not clickable. If the invite is revoked, a banner at the top notes "The redemptions below represent users who registered before revocation."

**Invites outlive their creator's account.** `invite_links.createdBy` has no CASCADE — when an admin is tombstoned, their invites stay live and any current admin can manage them. The list joins `users` to surface `createdByUsername`, which resolves to `'Deleted User'` when the creator has `isDeleted = 1` (matching the `sanitizeUser` convention).

**State ownership.** Invite CRUD is **not** in `settingsStore` — it's transient panel state owned by `RegistrationPanel` (`useState` for `tab`, `invites`, `invitesLoading`, modal flags). Pattern matches `UsersPanel`. Reasoning: invites are page-scoped, not session-scoped — caching them globally would just create staleness bugs when the panel reopens.

**Type shapes** (from `packages/shared/src/types.ts`):

```typescript
type InviteLinkSummary = {
  id: string;
  token: string;
  name: string;
  status: 'active' | 'expired' | 'exhausted' | 'revoked';  // derived; never stored
  maxUses: number | null;
  usedCount: number;
  expiresAt: number | null;
  revokedAt: number | null;
  createdBy: string;
  createdByUsername: string | null;  // 'Deleted User' when creator's isDeleted = 1
  createdAt: number;
  lastRedeemedAt: number | null;  // epoch ms of most recent redemption; null when usedCount = 0
  url: string;  // server-built `https://<host>/register?invite=<token>` — clients MUST NOT assemble
};

type InviteRedemption = {
  id: string;
  userId: string | null;       // null only on hard-delete (defensive — tombstone keeps row populated)
  registrantUsername: string;  // snapshot at registration moment
  currentUsername: string | null;
  isDeleted: boolean;
  redeemedAt: number;
};
```

See [api.md → Admin: Invite Management](api.md#admin-invite-management-routesinvitests--admin-required) for full endpoint signatures and the [auth.md → Invite Tokens](auth.md#invitations) section for the redemption transaction + audit trail.

#### StoragePanel

Manages: storage overview, file type breakdown, upload and sticker size limits, orphan cleanup, stale upload cleanup, media retention cleanup, automatic cleanup.

- **Stats grid:** 6 cards (total files, referenced, orphaned, unlinked uploads, dangling records, stale uploads) with byte formatting
- **File type breakdown:** List of categories (image/video/audio/document/other) with file counts and sizes
- **Upload limit:** Number input in MB or GB with save button, persisted via `updateInstanceSettings({ maxUploadSizeMb })`; a second input sets the sticker limit (`maxStickerSizeMb`)
- **Orphan cleanup:** Two-step (preview dry-run, then live). "Clean Up Now" disabled until preview completes
- **Media retention:** Age-based cleanup with configurable days input. Same two-step preview/execute pattern.
- **Stale uploads:** Sweep of abandoned `.tus/` sessions older than a number of hours. Same two-step pattern.
- **Automatic cleanup** (`DiskCleanupSection`): current disk usage, the enable toggle, start and target levels, minimum age, the last run and "Check now".
- "Refresh Stats" link at bottom re-fetches all stats

#### StreamingPanel

Manages: bitrate range (min/max/step), custom bitrate toggle, resolution/framerate allowlists, bitrate matrix, webcam policy (`camera`).

- **Its own load:** the panel calls `fetchStreamingLimits()` on mount and reads the outcome from the store afterwards (the action swallows its error, so "the document arrived" is the signal). Until it does, the panel shows the loading line; a load that leaves the document null shows the panel's rose failure block, the same treatment its save errors use, with a Retry that stays in place and is disabled while the request is in flight.

- **Bandwidth section:** Range sliders + number inputs for min/max bitrate. Step size via preset pills (100, 250, 500, 1000, 2500, 5000 kbps) + custom number input.
- **Custom Bitrate toggle:** Controls whether users can set their own bitrate vs using matrix defaults
- **Quality section:** Toggle pills for each resolution (540p, 720p, 1080p, 1440p, 4K, Native) and framerate (30, 45, 60, 75, 90, 120 fps). At least one of each must remain enabled.
- **High-end warning:** Shown when resolutions >= 1440, Native or framerates >= 75 are enabled. Warns about CPU/GPU/bandwidth requirements.
- **Bitrate matrix:** Interactive grid of resolution x framerate cells. Displays in Mbps (stored as kbps). Click to edit. Overridden cells highlighted in accent-primary. Cells exceeding maxBitrateKbps highlighted in amber.
- **Scale slider:** Multiplies all matrix values by 0.5x-2.0x. Captures snapshot on drag start, applies factor during drag, releases on pointer up.
- **Save payload:** Only cells differing from defaults are sent as `bitrateMatrixOverrides`; identical-to-default cells are omitted (sparse representation). If no overrides, `null` is sent.

#### UsersPanel

Manages: user list with search/filter/sort/pagination, admin promotion/demotion, password reset, account deletion.

- **Search:** Debounced (300ms) text input, resets to page 1 on change
- **Filters:** Role (admin/non-admin/bot), show deleted, joined-after/joined-before date pickers, sort dropdown
- **"Clear filters" link:** Visible when any filter/sort/search is active. Resets all to defaults.
- **Page size:** Fixed at 50 (not user-configurable)
- **Pagination:** Previous/Next buttons, "Page X of Y (N users)" label
- **User rows:** Avatar, exact username, display name, badges (Admin amber, bot, Deleted rose), join date
- **Action buttons** (per user, hidden if deleted):
  - Shield icon: promote/demote native admin. Demotion requires ConfirmDialog and cannot remove the last admin.
  - Key icon: reset native password. Requires ConfirmDialog. Shows temporary password inline only to the owning session.
  - Trash icon: delete user. Disabled for self. Requires ConfirmDialog (danger variant).
- **Temp password display:** Appears inline below the user row after successful reset. Includes copy-to-clipboard button and "Shown once" notice.

#### GamesPanel

Manages instance-wide voice-channel game plugins (`GET`/`POST`/`PATCH`/`DELETE /api/admin/games*`). See [games-platform.md](games-platform.md).

- **Install form:** Accepts a `manifest.json` URL, reads it (`POST /api/admin/games/preview`) and shows the name, version and requested permissions in a `ConfirmDialog` before anything is downloaded. An update that asks for more waits in the game's card for **Approve and update**. Carries a clear trust notice (game server plugins execute code on the server; their own process contains damage but is no sandbox against hostile code, so only instance admins can install them).
- **Installed game list:** Displays each plugin's icon, name, installed SemVer version, author, manifest URL, and status (`installed`, `installing`, or `error` with `lastError`).
- **Per-game controls:** Toggle **Available on this instance** (`disabled`: ends open rooms and hides the game from every space), **Roll back** to the kept previous version (`POST /api/admin/games/:gameId/rollback`, also turns auto-update off), toggle **Auto-update** (`autoUpdate`), toggle **Enabled by default** (`enabledByDefault` for spaces without an explicit override), trigger an immediate **Update** check (`POST /api/admin/games/:gameId/update`), or **Remove** the plugin (with `ConfirmDialog`). Removing the default Juno plugin does not trigger re-seeding on future boots (`instance_settings.default_games_seeded = 1`).

---

## Data Flow: Settings Update Lifecycle

```
[Admin UI Panel]
  → local draft state (useState)
  → user clicks Save
  → settingsStore.updateStreamingLimits() / updateInstanceSettings()
    → api.settings.updateStreaming() / updateInstance()
      → PATCH /api/settings/streaming or /api/settings/instance
        → Server validates each field
        → Cross-field validation (min < max for bitrates)
        → db.update(instanceSettings).set(updateData).where(id=1)
        → db.select fresh row → serialize → return
    → store.set({ streamingLimits: updated }) / set({ instanceSettings: updated })
  → UI re-renders from store, draft resets to match
```

---

## Cross-References

- **Database schema:** [database.md](database.md) -- `instance_settings`, `users`, `spaces` tables
- **API endpoints:** [api.md](api.md) -- Full endpoint listing for admin, settings, instance routes
- **Voice/streaming:** [voice.md](voice.md) -- Client-side enforcement of streaming limits
- **Permissions:** [permissions.md](permissions.md) -- Admin flag is separate from RBAC; `isAdmin` is a user-level column, not a permission bit
- **Games platform:** [games-platform.md](games-platform.md) -- Instance-level game plugin installation, auto-update, and draining
