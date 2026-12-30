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
(`primary` in `crates/ui/src/people/activity.rs`).

## Game icons

An activity's picture is a URL in `assets.largeImage`. For games, the app for computers takes the icon
from the player's own machine, uploads it to the server (`POST /game-icons`) and reports that URL; no
outside art service is asked. Limits, storage and retention: [uploads.md](uploads.md#game-icons).

## What clients must keep

- Send the current list again after every `ready`; the server may have forgotten it.
- Debounce (5 s for games, 500 ms for media), but send an empty list at once. Also wait until the 3 s
  of the server are over, as a report sent sooner is lost.
- Send nothing while `showActivity` is off.
- Positions are relative: a receiver re-anchors `playback.positionMs` to its own clock instead of
  trusting the sender's `timestamps`.
- Renamed, hidden and hand-added games are a client matter; the server sees ordinary `playing`
  entries.

## Finding out what somebody does

Only the app for computers does this. A browser and Android show what others do and report nothing.

`crates/activity` finds out what somebody does and knows no screens. `crates/ui` sees it as the
trait `Detector`, which `Host::detector` gives; `crates/client/src/activity` holds the rules of
what is told.

| What | From where |
|---|---|
| Processes | read from the system, every 15 s; no other program is started |
| Which of them are games | the list `crates/activity/resources/games.json`, and on Linux also what Steam, Heroic, Bottles, Lutris, GOG and Flatpak installed. Anybody can add a program that runs by hand |
| What games tell | the socket or pipe that Discord has for it (rich presence). A name that Discord itself listens at is left to it |
| Media on Windows | the events of `GlobalSystemMediaTransportControls` |
| Media on Linux | MPRIS signals on the session bus; `Position` is read as well |
| Media on macOS | the notices of Spotify and Music |
| Streaming | the logs of OBS Studio and Streamlabs |

The list of games is the one that came with the app, or a newer one that it fetches from the same file on
`master`. **That file cannot move**: installed apps know its address.

What other programs can do to the rich presence server is limited: 32 connected at once, 1 MiB per
message, 50 messages per second, 10 s to say who they are and to take an answer. Pipes and sockets
that somebody else owns are left alone.

What a person decides about their games is kept on the device per server and account, and stays
when they sign out. A picture is uploaded once and again before the server forgets it; others are
told of a game without its picture if that takes over 4 s.

`cargo test --release -p veyvox-activity --lib what_it_costs -- --ignored --nocapture` says what
watching costs. On a desktop with 366 processes one look took 11 ms, and a minute 0.12 % of one core.

## Where it is

| Path | What |
|---|---|
| `crates/services/src/presence.rs`, `presence/` | status, activities, their limits |
| `crates/server/src/ws/` | the events |
| `crates/activity/` | what runs, plays and is told by games, on this computer |
| `crates/client/src/activity/`, `crates/client/src/world/activities.rs` | what a client tells, and how far something is that plays |
| `crates/ui/src/activity/`, `crates/ui/src/windows/settings/games/` | telling it, and the settings |
| `crates/ui/src/people/activity.rs` | showing what others do |
