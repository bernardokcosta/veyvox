# Space soundboard

Upload refusals use the common remaining-wait contract (`retryAfter`,
`Retry-After`, optional `rateLimitScope: resource`); quotas stay unchanged.
The HTTP coarse guard is independent of authenticated upload/play budgets.

Shared clips belong to the space. The client uses the selected server's API,
token and row ids for every request.

## Storage and media

Migration `0041_dark_mulholland_black` creates `soundboard_settings` (one row per space;
absent rows read the shared defaults) and `soundboard_sounds` (indexed by space).
Settings: enabled, member uploads, duration cap in seconds, and collection
capacity. Defaults: enabled, members may upload, 30 seconds, 100 sounds.
Capacity is configurable from 1 to 100; the duration cap accepts 0.1–30 seconds
with no unlimited option (product ceiling `MAX_SOUNDBOARD_SECONDS`). Migration
`0042` tightened the column defaults and backfilled legacy null caps to 30;
older rows above the ceiling keep their values but are clamped to 30 on read,
and clips above the current cap keep their rows while playback refuses them.
Space deletion cascades both tables; hard account deletion cascades its clips.

The browser decodes a picked or dropped audio file locally, shows a waveform to
trim it on, and plays a private preview (see "Adding a sound"). Confirmation
downmixes the selection to mono, resamples to 48 kHz, applies the clip volume
(10–200%, clipped at full scale) and encodes signed 16-bit PCM WAV with a 5 ms
boundary fade. The volume is part of the uploaded audio, not a stored setting.
Only the selection is uploaded, as base64 JSON. Browser-decoded source audio is bounded to 50 million channel-samples;
source and encoded files have a 20 MiB ceiling. The instance's upload ceiling
can further restrict the encoded file. No new dependencies or ffmpeg required.

The server accepts only the exact canonical 44-byte PCM header, checks every
field, rejects trailing/truncated data, derives duration from the sample count,
and applies the current space cap. Metadata/MIME/client durations are not trusted.
There is no unlimited duration: the product ceiling is 30 seconds, and file
size limits apply on top. Legacy rows above the ceiling are clamped to 30 on
read (migration `0042` also backfilled null caps and tightened the defaults).
Clips must be at least 0.1 seconds. Files use fresh snowflake `.wav` filenames
in `UPLOAD_DIR`; stored references protect them from `cleanupStorage`. Deleted
clips and space/account cascades leave orphan files for the existing janitor.
The ordinary public-link upload endpoint serves clips with its Range, caching
and sandbox policy. Links are public like chat attachments, not access-revocable.
Upload publication/quota checking is synchronous with its database transaction,
so the janitor cannot race a new file. Write/database errors clean up the file.

## API and authorization

All catalog/mutation/play endpoints require JWT and actual space membership,
including instance administrators. Paths under `/api/spaces/:spaceId/soundboard`:

| Method | Suffix | Contract |
|---|---|---|
| GET | empty | `{settings, sounds}` |
| PATCH | `/settings` | Full `SoundboardSettings`; requires MANAGE_SPACE |
| POST | empty | `{name, emoji, audio}`; name 1–48 chars, icon 1–16; returns clip (201) |
| PATCH | `/:soundId` | `{name, emoji}`, both required, same limits as upload; own clip or MANAGE_SPACE; returns clip |
| DELETE | `/:soundId` | Own clip or MANAGE_SPACE; `{success:true}` |
| POST | `/:soundId/play` | `{channelId}`; `{success:true}` |

Non-managers upload only with ATTACH_FILES at space scope and member uploads
enabled. Disabled panels refuse uploads and playback, but retain their catalog
and allow management, editing and deletion. Per-account uploads: 10 per minute;
edits: 30 per minute, because each one makes every client read the catalog again.
An edit changes only the name and icon, never the audio, the uploader or the id, so
shortcuts and favorites stay on the clip. Capacity is
checked at insertion. Settings accept 0.1–30 seconds; lowering a cap
retains existing clips but disables playback above it. Settings changes do not
truncate or stop an already-running clip.

Playback checks that the caller owns an active voice socket in the named voice
channel, that the channel and clip belong to this space, and that the caller has
VIEW_CHANNEL, CONNECT and SPEAK there. Space/permission mute and deafen block
playback; self microphone mute does not (the soundboard is separate from mic
capture). User and room each allow one play per two seconds, preventing multiple
members from bypassing the room budget.

Playback requires an **open** voice-owning socket. A signaling-only reconnect
rebinds it through the existing `voice_join` resume even while the server's
snapshot still lists the participant in grace; LiveKit need not reconnect.
Closed/missing sockets or a different room return `soundboard_voice_required`.
Moderator/permission mute returns `soundboard_muted`, self/space deafen returns
`soundboard_deafened`, and a missing channel permission returns
`missing_permission` with its existing permission detail. Checks are not bypassed.

The user and room budgets are consumed atomically: a room refusal never starts
or extends the rejected actor's personal cooldown. A 429 includes `Retry-After`
in seconds, rounded up from the actual remaining delay. Clients also receive
the same numeric `retryAfter` in the JSON error body, since
cross-origin browsers cannot read an unexposed `Retry-After` header. Buttons and shortcuts
share one in-memory submission/cooldown state, revalidate the current session,
permissions and catalog before sending, and never automatically replay a sound.
Reset invalidates pending submissions; an older response cannot unlock a new
session's playback. The shared visibility-aware second beat re-enables controls
after cooldown without creating per-sound timers.

Errors: `soundboard_disabled`, `soundboard_invalid_audio`,
`soundboard_duration_limit` (`max`), `soundboard_full` (`max`),
`soundboard_not_found`, plus existing authorization/validation/rate-limit codes.

## Realtime and output

`soundboard_updated {spaceId}` goes to space members after upload/edit/delete/settings
writes. Clients refetch only catalogs already loaded; origin/account/space keys
and monotonic request generations reject late replies after reset/refetch.

`soundboard_play {channelId, spaceId, sound}` goes only to the voice-owning open
socket of each current room participant who remains a member with VIEW_CHANNEL
and is not deafened. No other tabs, rooms or disconnected sockets receive it.
Clients additionally check the current channel, its space and the LiveKit
connection, fetch a bounded file from the serving origin and decode it locally.
Playback goes to AudioManager's master bus, respecting the selected output
device, compressor and output volume, never to the microphone or a new LiveKit
track. One clip plays locally at a time; a new clip replaces the previous one.
Room changes, disconnect, logout and deafen stop/abort playback. The panel has
an independent local volume and a local Stop; these do not affect other listeners.
Network/decode failures show a localized warning. Playback is best-effort, not
sample-synchronized: each listener starts once their download/decode completes.
Shared clips and private upload previews hold the audio context during startup
and playback, releasing it on completion, replacement, stop or failure. A stale
decode or resume cannot restart a canceled clip or release a newer one's hold.

## UI

There are two surfaces over the same catalog:

- **Compact panel** (`SoundboardQuickPanel`): what `SoundboardButton` opens in the
  voice sidebar, the call's control bar and the mobile call controls. A glass
  popover beside the button, a bottom sheet on phones. It only plays: favorites
  first, then every sound, the local volume and Stop, and a search from 11 sounds
  up. Its open state belongs to each button, because two of them can be on screen;
  `onOpenChange` lets the control bar stay up while the panel hangs off it.
- **Full panel** (`SoundboardController`, `soundboardStore.open`): opened from the
  compact one. `SoundboardLibrary` lists every sound with play, private preview,
  favorite, shortcut, name/icon editing in the card and deletion, and opens the
  editor in the list's place. It keeps one height, and the list scrolls inside it.

Space Settings > Soundboard is a lazy-loaded management panel, accessible only
with MANAGE_SPACE, that shows the same library without playback or shortcuts.
`soundboardStore.playingId` is the clip this client is loading or playing, from
anyone, including a private preview; both panels mark it.
Existing matte/glass/input tokens are reused; the mobile control row wraps.
All copy and error codes ship in every locale catalog. Workbench:
`dev-soundboard.html`, over a stubbed API.

### Adding a sound

`SoundboardUpload` takes a file from the picker or dropped anywhere on the library.
The name starts as the filename with its separators turned into spaces; the icon
comes from the app's emoji picker. On `SoundboardWaveform`:

- an edge trims (also with the arrow keys: 0.1 s, or 1 s with Shift), the middle
  moves the selection, and anywhere else starts a new one;
- a drag never leaves the audio nor exceeds the space's duration cap. The number
  fields can, and then the error and "Use full audio" show and adding is blocked;
- zoom doubles up to about 2 seconds across the view. The ruler does not take
  drags, so a finger scrolls a zoomed waveform by it.

The drag rules are pure functions in `utils/soundboardSelection.ts`.

## Favorites and shortcuts

Favorites are device-local and use the same keys as shortcuts. Deleting a sound
here forgets both; a deletion by someone else leaves an entry that matches nothing.

Shortcuts are device-local preferences keyed by account, origin, space and sound,
never shared with other members. They match physical keys and exact modifiers,
ignore repeated/composing events, text inputs and dialog focus, and require an
active authorized space voice session. Duplicate shortcuts within the current
space and conflicts with voice controls are refused. Backspace/Delete clear a
binding. They work **only while the app is focused**, including Electron; no
background OS shortcut registration is added. DM calls have no space soundboard.
