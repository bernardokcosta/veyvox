# Real-time games inside a call

## Problem

A game plugin can exchange state only through its server entry: 60 commands a
minute over HTTP and a "something changed" event on the WebSocket. That suits
Juno and Jolf. It does not carry a real-time game in which one player's machine
simulates and sends 20 to 30 small snapshots a second to one to five others.

Reading the host for such a game also showed that:

- `GameSession` unmounts the iframe whenever the voice connection is not
  `connected`. A network blip on the simulating player's side ends the match
  for everybody. Entering browser fullscreen reloads it too, because the portal
  the iframe lives in changes its container.
- The asset policy has no `worker-src`, so a game cannot start the `blob:`
  worker that keeps a hidden page simulating.
- A manifest without `permissions` gets the whole permission list, so a new
  permission would be granted to games nobody asked about.
- `host:focus_changed` mixes "not on screen" with "deafened" and "a dialog is
  open", so a game cannot tell whether it may stop drawing.
- The iframe never gets keyboard focus by itself, and once it has it the
  browser's push-to-talk hears nothing.

## Decision

### Transport: the call's LiveKit room, behind the bridge

`game:realtime_open` opens a channel for the game room on screen. The host sends
with `publishData` on topic `game:<gameId>:<roomId>` and an explicit
`destinationIdentities`; the iframe keeps `connect-src 'none'` and never sees a
token, an identity string or a socket. Tokens already carry `canPublishData`.

- `fast` is LiveKit's lossy channel (unordered, no retransmission), `reliable`
  its ordered one.
- A peer is a participant of the LiveKit room whose voice status, which the
  server checks (`ConnectionManager.setVoiceGame`), names the same game room.
  Checked when sending and when receiving. `from` is the LiveKit identity.
- `useLiveKit` sends every packet with a `game:` topic to `gameDataBus` before
  `handleDataReceived`, whether or not a game is listening. Voice never parses
  one.
- Nothing waits in a queue of ours. A `fast` message that finds the buffer above
  its low mark, or the room reconnecting, is dropped. `reliable` is refused once
  256 KiB are waiting in the SDK.

Two consequences of LiveKit and the voice status travelling separately:

- A newcomer's first `reliable` message can arrive before the status that makes
  them a peer. It is held for up to 3 s, bounded, and delivered in order.
- A peer whose connection drops stays listed for 15 s with `connected: false`.
  One who closed the game leaves the list after 1.5 s, which is long enough for
  the empty status a re-registration may send first.

Alternatives:

- *A WebSocket relay on the Veyvox server.* TCP only, so one lost packet stalls
  every later snapshot, and it puts game traffic on the event loop that serves
  chat.
- *WebRTC between the iframes.* Needs `connect-src`, exposes players' addresses
  to each other and needs its own TURN. (Taken up again by the host page, not the
  iframes, in [2026-12-27-direct-game-links-design.md](2026-12-27-direct-game-links-design.md).)
- *LiveKit data tracks.* A new API in the client SDK and one more thing the
  self-hosted server has to support.

### Permission: `realtime.data`

A fifth entry of `GamePluginPermission`, approved like the others. The list a
manifest without `permissions` stands for is frozen as
`LEGACY_GAME_PLUGIN_PERMISSIONS` (the four that existed), for manifests, for rows
with a null `approved_permissions_json` and for bundles without a stored manifest.

The client learns it per *room*, not per game: a room stays on the version it was
created with, and that version keeps its permissions. The server adds
`features: { realtime?: 1 }` to each listed room and to the created one, and the
bridge passes it on in `host:init`. No schema change.

### The iframe outlives a reconnect

`GameSession` keeps the iframe while the call is recovering (`reconnecting`,
`connecting` in the same channel, or an automatic rejoin pending), for up to
60 s. Leaving, changing channel or a definite loss still unmounts it.

The iframe lives in a host element that stays in `<body>`. In fullscreen it has
to be inside the fullscreen element, and it goes there with
`Element.moveBefore()`, which keeps an iframe running. Browsers without it reload
the game, as every browser does today.

### Policy and sandbox

`worker-src blob:` on game assets. A `blob:` worker inherits the policy of the
document that made it, `connect-src 'none'` included, so it can compute but not
reach the network. The sandbox gains `allow-pointer-lock`; `allow` lists
`fullscreen`, `gamepad` and `autoplay`. `allow-same-origin` stays out.

### Smaller additions to the bridge

All optional: a host that does not know a message ignores it, and so does a game.

- `host:visibility_changed { visible, reason }`; `focus_changed` stays as it is.
- The iframe takes keyboard focus when the game is shown. Not when that would
  silence the browser's voice shortcuts: with a local shortcut set, only a game
  that relays keys (it sent `game:set_keys`) gets it.
- `game:key_event { code, down }` feeds the local shortcut matcher, for
  push-to-talk, mute and deafen only, while the iframe has the focus.
  Everything it holds is released when that focus ends, by any route.
- `game:set_keys { codes }` names the keys the game uses; a clash with
  push-to-talk gives one notice.
- `game:set_presentation { immersive, orientation, keepAwake }` on phones. The
  microphone and leaving stay on screen as a small floating control.
- `game:audio_register_sfx { id, wavBytes }`, then `game:audio_play_sfx` with
  `sfxId`, plays generated sound through the master output.

Android's WebView offers neither fullscreen, orientation lock nor wake lock, so
the shell gains one page-to-shell message, `presentation`. An older APK ignores it.

## Trust

A game is code an instance admin approved, in an opaque-origin iframe. New with
this change:

- It can send bytes to people who opened the same room, within the limits.
  Receivers apply the limits too, so a modified client cannot flood one that is not.
- While it has the focus it could fake the key press of a voice shortcut. It is
  not told which keys those are, at most six are held at a time, camera, screen
  share and hang-up are excluded, and the microphone state is always shown.

## Checks

Unit tests for the channel, the permission list, the policy, the session hold and
the key relay. End to end: a local LiveKit, real browsers, a small fixture game;
two players and a bystander, signal and full reconnects, a hidden host window, and
six players with voice and a screen share, recording latency.
