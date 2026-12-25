# Editing the name and icon of a soundboard clip

## Problem

A clip's name and icon are fixed at upload. Correcting a name left over from a
file ("VID_20260101_123456") means deleting the clip and uploading it again, which
gives it a new id: every member loses their shortcut and favorite for it.

## Decision

`PATCH /api/spaces/:spaceId/soundboard/:soundId` with `{name, emoji}`, both
required and with the limits of the upload. It returns the clip.

- **Who:** the uploader or MANAGE_SPACE, the rule deletion already has. It works
  while the soundboard is disabled, as deletion does.
- **What it cannot change:** the audio, the uploader and the id.
- **Realtime:** the existing `soundboard_updated`. No new event and no schema change.
- **Budget:** 30 edits a minute per account, because each one makes every loaded
  client read the catalog again.

## Alternatives

- Optional fields: the only client always has both values, so a partial body would
  add a case nobody sends.
- Replacing the audio too: a shortcut would silently start playing something else.
  Deleting and adding says what happens.
