# Space soundboard

Short sounds that belong to a space, for its members to play in a voice channel.

## Rules people rely on

- Only members of the space, instance admins included, can read or change its soundboard.
- A clip is at most 30 s and at least 0.1 s. A space holds at most 100.
- Editing changes only name and icon, so favourites and shortcuts stay on the clip.
- A clip's file is public to whoever has its address, like any upload.

## API

All under `/api/spaces/:spaceId/soundboard`. Outsiders get `space_not_found` or `not_space_member`.

| Route | Body and answer | Who |
|---|---|---|
| `GET` | `{settings, sounds}`, newest first | Members |
| `PATCH /settings` | All four settings | `MANAGE_SPACE` |
| `POST` | `{name, emoji, audio}` → `201` sound | See below |
| `PATCH /:soundId` | `{name, emoji}` → sound | Its uploader or `MANAGE_SPACE` |
| `DELETE /:soundId` | | Its uploader or `MANAGE_SPACE` |
| `POST /:soundId/play` | `{channelId}` | Whoever is in that call, see "Playing" |

Settings: `enabled` (true), `allowMemberUploads` (true), `maxDurationSeconds` (30, from 0.1 to 30),
`maxSounds` (100, from 1 to 100). Other values are `validation_failed`.

A sound: `id, spaceId, uploaderId, name, emoji, filename, durationSeconds, createdAt`. Name 1 to 48
characters, emoji 1 to 16.

**Adding** needs `MANAGE_SPACE`, or `ATTACH_FILES` on the space while member uploads are on. A
disabled soundboard refuses new clips but still allows editing and deleting.

`audio` is base64 of a WAV file with exactly the plain 44-byte header: PCM, mono, 48 kHz, 16 bit,
nothing after the samples. The server computes the duration from the samples. Nothing the client
says about it is believed. At most 20 MiB, and no more than the instance's upload limit.

| Refusal | Meaning |
|---|---|
| `soundboard_disabled` | Turned off in this space |
| `soundboard_invalid_audio` | Not that WAV, shorter than 0.1 s, or too large |
| `file_too_large` | The request body is far too large |
| `soundboard_duration_limit` (`max`) | Longer than the space allows |
| `soundboard_full` (`max`) | No room |
| `soundboard_not_found` | No such clip in this space |
| `missing_permission` | |
| `rate_limited` | 10 uploads or 30 edits a minute per account |

Every change sends `soundboard_updated {spaceId}` to the members; clients read the board again. Edits
are limited for that reason.

Lowering the duration cap keeps longer clips. Deleting a clip, or the space, deletes the file. Clips
stay in the space when their uploader deletes the account. Files are `<id>.wav` with the other
uploads and are served as in [uploads.md](uploads.md#serving).

## Playing

The server tells the clients of a call to play a clip. It does not send the sound itself.

- `{channelId}` names a voice channel of the clip's space (`channel_not_found`). The caller is in it, on
  an open connection that owns their voice (`soundboard_voice_required`), with `VIEW_CHANNEL`, `CONNECT` and
  `SPEAK` there.
- Muted or deafened by a moderator or by permission blocks it (`soundboard_muted`,
  `soundboard_deafened`), as does being self-deafened. A muted microphone does not.
- A disabled soundboard refuses (`soundboard_disabled`), as does a clip over the current cap.
- One play per 2 s for each user and for each room, so that several people cannot flood one. A
  refusal by one budget does not use up the other. `429` carries the wait.
- `soundboard_play {channelId, spaceId, sound}` goes only to the voice connection of each
  participant who is not deafened.

## Clients

- The browser decodes and trims the chosen file itself and uploads only the selection in the format
  above. The clip volume is mixed into the audio, not stored.
- A received clip is played only if the listener is still in that channel and not deafened, and the
  file name is `<digits>.wav`. It goes to the normal output (device and volume), never into the
  microphone. A new clip replaces the old one; leaving, deafening or signing out stops it.
- A sound is never played again on its own after an error or a reconnect.
- Favourites and shortcuts stay on the device, per account and space. Shortcuts work only while the
  app has focus, not in text fields or dialogs, and may not collide with voice shortcuts.

## Where it is

| Path | What |
|---|---|
| `crates/services/src/soundboard.rs` | Rules and storage |
| `crates/services/src/voice/sounds.rs` | Who can play in a call, and who hears it |
| `crates/server/src/http/soundboard.rs` | Routes |
| `packages/web/src/stores/soundboardStore.ts`, `audio/soundboardPlayback.ts` | Client state and playback |
