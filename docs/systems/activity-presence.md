# Presence and activity

Who is online, and what they are playing, listening to or showing as a custom status.

## Rules

- The server holds presence and activities in memory only. After a restart nobody is there until
  they connect. What a user chose (`online`, `idle`, `dnd`) is stored.
- `offline` cannot be chosen; it means no session. There is no automatic idle.
- Presence goes to friends, fellow space members and fellow conversation members, and to one's
  own sessions.
- With `showActivity` off, reports are ignored, and turning it off clears what is shown.
- `dnd` silences one's own alerts: no web push, and clients play no sound.

## Presence

The status is set by `PATCH /users/@me {status}` or the WS event `presence_update {status}`
(`status_invalid`). It is announced only while the user has a session.

`presence_update` to others carries the status and, when they changed, `activities`: absent means
unchanged, `[]` means none. A dropped connection gets 5 s before its activities are cleared and,
with no other connection, the user is shown `offline`; resuming in time changes nothing
([websocket.md](websocket.md)).

`ready.userActivities` holds the current activities of space members, conversation members and
friends. A user with none but a custom status appears there with one `custom` activity; live
updates do not add it. A changed custom status arrives as `user_updated`.

## Activities

A client (or bot) sends the whole list with `activity_update {activities}`.

| Field | Limit |
|---|---|
| list | 5 |
| `type` | `custom`, `playing`, `listening`, `watching`, `streaming`; required |
| `name` | required, ≤128 |
| `details`, `state` | ≤128 |
| `url` | http(s), ≤512 |
| `timestamps` | `{start, end}` in ms |
| `playback` | `{positionMs, durationMs}`; position ≤7 days, duration above 0 |
| `assets` | `largeImage`, `smallImage` ≤512; `largeText`, `smallText` ≤128 |

- A list over 5, or an entry without a valid `type` and `name`, discards the whole report. Other
  invalid optional fields and unknown fields are dropped. Nothing is answered.
- One change per 3 s, the rest dropped silently. A report with **fewer** activities is always
  taken, so a paused song does not stay shown.
- The activities belong to the session that reported them and go when it does.
- The server advances `playback.positionMs` by the time passed when it sends a list later.
- A bot may also have one fixed activity set by its owner ([bots.md](bots.md)), shown when it
  connects.

The first activity to lead with, by type: streaming, playing, listening, watching, custom
(`getPrimaryActivity` in `packages/shared`).

## Game icons

An activity's picture is a URL in `assets.largeImage`. For games, the desktop takes the icon from
the player's own machine, uploads it to the server (`POST /game-icons`) and reports that URL; no
outside art service is asked. Limits, storage and retention: [uploads.md](uploads.md#game-icons).

## What clients must keep

- Send the current list again after every `ready`; the server may have forgotten it.
- Debounce (web: 5 s for games, 500 ms for media), but send an empty list at once.
- Send nothing while `showActivity` is off.
- Positions are relative: a receiver re-anchors `playback.positionMs` to its own clock instead of
  trusting the sender's `timestamps`.
- Renamed, hidden and hand-added games are a client matter; the server sees ordinary `playing`
  entries.

How the desktop detects games and media: [desktop.md](desktop.md).

## Where it is

| Path | What |
|---|---|
| `crates/services/src/presence.rs`, `presence/` | status, activities, their limits |
| `crates/server/src/ws/` | the events |
| `packages/web/src/stores/activityStore.ts` | what the web client sends and shows |
