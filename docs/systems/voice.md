# Voice, Video & Calls System

LiveKit connection-state transitions and numeric disconnect reasons are reported
through [central diagnostics](diagnostics.md). Room/user identities, media, device
names and tokens are excluded. Reporting is best-effort and does not change
capture permissions, retry decisions or call lifecycle behavior.

Source files:
- Server: `routes/livekit.ts`, `ws/handler.ts`, `ws/events.ts`
- Client: `hooks/useLiveKit.ts`, `stores/voiceStore.ts`, `utils/voice.ts`, `utils/voiceActions.ts`, `utils/screenShare.ts`
- Shared: `packages/shared/src/constants.ts` (bitrate matrix, resolutions)
- Audio: `audio/AudioManager.ts`, `audio/SpeakingDetector.ts`, `audio/voiceGate.ts` + `audio/voiceGate.worklet.ts`

---

## Voice Channel Join Flow

The sidebar's status row places the RNNoise toggle immediately before Disconnect.
Its microphone-with-sparkle icon is always intact (never crossed out), mint when
active, with `aria-pressed` and localized help explaining that it does not mute.
It changes only the existing `rnnoiseEnabled` preference, not microphone mute or
other processing options. The former bottom-row slot now holds Games, alongside
camera, screen share and soundboard.

Space voice channels also support a shared [soundboard](soundboard.md). The host
authorizes playback and signals only participants' voice-owning sockets; clients
play through the existing master output bus, independently of microphone capture.

They also support native [Juno games](juno.md): 2–4 players, Games buttons in the
voice sidebar and desktop/mobile call controls that open a shared game list,
and a tile/focused table in the existing voice mosaic. The game
reuses voice membership and reconnect grace, never a screen-share publication;
minimizing the game does not leave it. This release does not support DM games.
Juno's focused table is bounded by actual mosaic width/height. Short focused games
compact/hide only the visual participant strip; no voice/LiveKit state changes.
Built-in computer seats are game-only practice participants, not voice bots; their
rounds award no XP, wins or ranked-round counters. Human-only
Juno XP aggregates completed rounds across the hosting space's voice channels;
the ranking view requires space membership but not voice. Active tables still
reuse the same media/signaling owner. Navigating ranking/results changes no
capture, mute, RNNoise or LiveKit state. See [juno.md](juno.md) for settlement and
retention rules.

1. Client sends `voice_join { channelId }` via WS

Selecting a native voice channel also clears any local outgoing DM ring
immediately. The sole server's `voice_join` replaces the old call; no alternate
origin leave/end is dispatched, and a delayed end echo cannot disconnect the new
space session.
2. Server checks CONNECT permission, enforces one-room-per-user
3. Server loads voice restrictions from DB (space mute/deafen)
4. Server broadcasts `voice_state_update { action: 'join', channelElapsedSeconds }` to space. `channelElapsedSeconds` is the whole occupied duration computed by the server, so client/server clock skew cannot change the channel timer; the client advances it from receipt time on one shared, visibility-aware one-second beat. The duration survives participant joins and reconnect grace, and resets when the last participant leaves.
5. Client calls `POST /api/livekit/token { channelId }` → gets JWT + LiveKit URL
6. Client connects to LiveKit room with token

### Join confirmation (desktop sidebar)

On the desktop layout a click on a voice channel row goes through
`hooks/useVoiceChannelClick` before `joinVoiceChannel`. Two persisted
`voiceStore` preferences drive it, both set in **User Settings → Voice →
Voice Channels** (desktop only; mobile has its own `MobileVoiceJoinSheet` on
tap):

| Field | Default | Meaning |
|-------|---------|---------|
| `voiceJoinConfirmEnabled` | `false` | On: a single click opens `VoiceJoinConfirmDialog`; a double click joins at once. Off: every click joins at once, the one-click join Veyvox always had. |
| `voiceJoinClickDelayMs` | `250` | How long a first click waits for a second one on the same channel before the dialog opens. Clamped to 100–1000 ms by `clampVoiceJoinClickDelay`, on write and on rehydrate. |

The browser does not expose the OS double-click interval, hence the setting.
The join itself always runs inside a click (the second click of a double
click, or the dialog's Join button), never from the timer, so the microphone
pre-arm below keeps its user gesture. Keyboard activation (`event.detail ===
0`) opens the dialog without waiting. Clicking the channel the user is live in
only navigates to it and never asks; a dropped session in that channel asks
like any other join. The dialog says what the join leaves: the current DM call,
or "your current voice channel", worded the same whether that channel is in
the selected space or another one (only the selected space's channels are
loaded, so a name could be shown for one case only). It closes itself when its
channel disappears.

### Voice presence bootstrap on mid-session space join

A client learns who is sitting in a space's voice channels from the WS `ready`
payload at connect time. Joining a space *without reloading* therefore needs the
same bootstrap for the new space, or its voice channels render empty until a
refresh. The server pushes a scoped `space_voice_state` snapshot from
`ConnectionManager.addUserSpace` (the single join chokepoint), and after a role
change to each member it may reach (`space_access_changed`), built by
`buildSpaceVoiceState(spaceId, userId)` — the same VIEW_CHANNEL-filtered helper
that feeds `ready`. The client applies it via `utils/voiceStateSync.applySpaceVoiceState`.
See `docs/systems/websocket.md` → "Mid-session space join" for the full rationale
(single ordered channel, no snapshot-vs-stream race).

### Microphone pre-arm (iOS user-gesture discipline)

`utils/voice.preArmMicrophone` (called by `joinVoiceChannel`, `startDmCall`, `joinDmCall` and `acceptIncomingDmCall`) fires `AudioContext.resume()` and `AudioManager.setInputDevice(inputDeviceId)` (which ends in `getUserMedia({audio:…})`) **synchronously inside** the click handler, before the `connectFn(channelId)` call. iOS Safari only surfaces the microphone permission prompt when `getUserMedia` is invoked from inside an active user-gesture; the original flow only acquired the mic in `useLiveKit`'s `syncMic` effect, which fires AFTER `room.connect()` resolves (token fetch + WS handshake), many awaits past the gesture window. iOS PWA standalone is especially strict and would silently never surface the prompt; the user would see "Waiting for others to join…" indefinitely until they locked/unlocked the device (which iOS treats as a fresh activation).

Pre-arm is fire-and-forget: the mic acquisition runs in parallel with the LiveKit handshake, and `AudioManager.inputSwitchChain`'s serialization guarantees `useLiveKit.syncMic`'s subsequent call short-circuits on the already-acquired `currentStream` (no double prompt, no second `getUserMedia`).

### Listener mode (`micPermissionDenied`)

When the user denies the prompt (or has previously denied at the OS level), the pre-arm's `setInputDevice` rejects with `NotAllowedError`. The `voiceStore.micPermissionDenied` flag is set to `true` and the LiveKit connect proceeds anyway — the user appears in the voice channel as a connected participant who can hear others but has no microphone publication. `useLiveKit.syncMic` checks the flag at the top of its body and skips the publish branch entirely.

The flag clears via:
- `requestMicPermission()` (in `utils/voice.ts`) — must be called from a user-gesture handler (button click). Clears `AudioManager.inputDenialError` cache, calls `setInputDevice` from a fresh activation. On success, sets `micPermissionDenied=false` and `useLiveKit.syncMic` re-fires (dep on `micPermissionDenied`) to publish the freshly acquired track.
- `voiceStore.leaveVoice()` / `handleForceDisconnect()` / `resetSession()` / `reset()` — flag resets so the next join attempts a fresh prompt.

UI affordances:
- **Mobile (`MobileVoiceFullScreen`):** banner below the header reads "Microphone access denied — You're listening only". A right-aligned "Allow microphone" button calls `requestMicPermission()`.
- **Desktop (`VoiceControlBar`):** *(Future)* — same listener-mode state needs a parity affordance. Desktop is unaffected by the iOS gesture-window bug in practice (browsers there prompt on `getUserMedia` regardless of activation state), but if a desktop user denies the prompt, the same flow applies.

`AudioManager.inputDenialError` caches the most recent `NotAllowedError`. Subsequent `setInputDevice` calls re-throw the cached error rather than firing a second `getUserMedia` — iOS otherwise would queue a second prompt that has lost its activation, leading to a silent hang. Cleared by `AudioManager.clearInputDenial()` (called from `joinVoiceChannel`'s pre-arm and from `requestMicPermission`).

**Token grants (space channels):**
- SPEAK → can publish MICROPHONE + CAMERA
- STREAM → can publish SCREEN_SHARE + SCREEN_SHARE_AUDIO
- Missing permission → grant excludes those sources

**Token grants (DM calls):** Always full (canSpeak=true, canStream=true)

**Identity format:** `{userId}:{username}`, TTL: 1 hour, Room: `{channelId}` or `dm-{dmChannelId}`

**Multi-tab:** Each user has one `voiceWs` binding. New tab → old socket gets `voice_disconnected { reason: 'displaced' }`

**Transient reconnects:** Closing the voice-owning WebSocket starts a 60-second
server grace period instead of immediately removing the participant. A
`voice_join` for a space session, or `voice_status` for a DM call (which has no
`voice_join` event), received from the replacement socket rebinds the existing
session without a leave/join broadcast. A status message alone cannot claim a
space voice session from an ordinary second tab. Explicit leave, moderator
disconnect, displacement, and rejected joins remain terminal and clean up
immediately — a join refused for the room the user is still holding ends that
session on the spot rather than letting it idle out the grace period.

A short LiveKit reconnect is not a leave for the sounds: `SoundController` counts the user in the room while `voiceConnectionStatus` is `reconnecting` (`isInVoiceRoom`), so neither the disconnect nor the join cue plays, and it keeps its participant and stream-watcher baselines until the room is connected again (a full reconnect drops every remote participant in between). `useLiveKit` sets `isLiveKitConnected` and the status in one update, for a signal resume (`SignalReconnecting`) as for a full reconnect. A reconnect that gives up plays the disconnect cue.

On the client, a LiveKit disconnect is terminal only for `DUPLICATE_IDENTITY`,
`PARTICIPANT_REMOVED` and `ROOM_DELETED`. Every other reason keeps
`currentVoiceChannelId` so the session can be resumed, and surfaces a Retry
action (`VoiceControls` on desktop, `MobileVoiceMiniBar` on mobile). Because the
channel ID outlives the connection, `joinVoiceChannel` treats re-selecting the
current channel as a reconnect whenever `voiceConnectionStatus` is
`disconnected`, and as a no-op otherwise.

**A failed return keeps the call.** `connect(id, isDm, { keepIntent: true })` is
what Retry, re-selecting the kept channel and the automatic rejoin use. When it
fails the channel or DM call stays selected with `network_disconnect`, so Retry
stays too. It leaves with `connect_failed`, as a failed first join does, when
the token route refuses the call itself (HTTP 401, 403 or 404).

**Automatic rejoin** (`utils/voiceAutoRejoin.ts`). An established session that
LiveKit gave up on (never one of the terminal reasons above, nor a first join
that failed) is rejoined by the client:

- Five attempts, 2, 5, 15, 30 and 60 seconds apart, one at a time; `online` and
  the page becoming visible bring the next one forward. It gives up 180 seconds
  after the drop by wall clock, so it cannot open the microphone long after a
  sleep. Then the ordinary Retry state remains.
- The room, the mute and the deafen are kept. The camera and a screen share stay
  off, as on any connect.
- It ends as soon as the call is no longer the one the store holds: leaving, a
  moderator disconnect, another channel, a DM call, an outgoing ring, the DM call
  ending, sign-out. Any other `connect()` or a `disconnect()` cancels it too.
- **Another device of the same account.** Joining the LiveKit room would remove
  that device, and `voice_join` would take its seat, so an attempt needs an open
  signalling socket and a roster received from it. The user listed in another
  call ends the rejoin. The user listed in this one counts as this client's own
  seat only if the roster never changed hands since the drop; after a new `ready`
  the rejoin waits for the row to go, which for its own seat happens when the
  60-second grace ends.

`voiceRejoinPending` is true for the duration. The status reads "Reconnecting…",
Retry stays available (it connects now), and `hasVoiceSession` counts it as a
session so an app update does not reload the page.

---

## Signaling resume and connection status

On the first `ready` from a replacement WebSocket, a client still holding a
live/connecting/reconnecting space voice session reasserts `voice_join` and
voice status even when the server already lists its row in the room. Presence
in the grace snapshot does not mean the new socket owns voice. A same-socket
permission refresh does not rejoin, and disconnected Retry intent or voice
held on another origin is not claimed. DM calls keep their existing
`voice_status` resume path. Signal-only reconnects remain `isConnecting` in
the hook, and a disconnected SDK state never briefly becomes `connecting`.

## DM Call State Machine

States: `ringing` → `active` → destroyed

A call's rules depend on its conversation. A 1-on-1 call ends when either side
ends or declines it. A group call is shared: members come and go, and it ends
only when nobody is left in it. The room records which kind it is when it is
created (`DmRoomMeta.group`, from `isGroupConversation` in
`utils/dmConversation.ts`: a group has a non-null native owner ID).

| Event | 1-on-1 | Group | State |
|-------|--------|-------|-------|
| `dm_call_start` | Room created, caller bound, 60s timeout starts | same | ringing |
| `dm_call_incoming` | Broadcast to DM members (excludes caller) | same | ringing |
| `dm_call_accept` | First accept: ringing→active, caller and acceptor seated | same; later accepts join the running call (late join) | active |
| `dm_call_reject` | Room destroyed, `dm_call_rejected` to all members | Decliner added to `declinedUserIds`, `dm_call_rejected` to the decliner only. If the call still rings and every member but the caller has declined, it ends as in a 1-on-1. Ignored from the caller or a participant | destroyed, or unchanged |
| `dm_call_end` | Room destroyed, `dm_call_ended` to all members | From the caller of a call nobody joined: ends it. From a participant: that participant leaves (`voice_state_update` leave), and the call ends when it was the last one. From anyone else: ignored | destroyed, or unchanged |
| Timeout (60s) | Still ringing: room destroyed, `dm_call_ended` | same (nobody but the caller joined) | destroyed |

Ends go through `ConnectionManager.endDmRoom`, which unbinds the voice
sessions, sends a `voice_state_update` leave for each participant still
seated, then the end event. A ringing call its caller leaves behind by
starting another call or joining a voice channel ends the same way, through
`endRingingCallsPlacedBy`. A leave the ConnectionManager makes itself
(voice-session grace, account deletion or movement to another native room) goes through
`leaveCurrentRoomAnnounced`, which tells the room's viewers and ends a DM call
it leaves empty. The group
rules live in `leaveGroupDmCall` and `declineGroupDmCall` on the
ConnectionManager, used by the native handlers (`ws/events.ts`).

**Starting a call in a DM that has one.** `dm_call_start` in a DM whose call
is hosted here joins that call for a member who is not in it (the same path as
`dm_call_accept`), so two members pressing call at once end up in one call. A
member already in it (a participant, or the caller of a call still ringing,
from another tab) gets `error { code: 'dm_call_in_progress', dmChannelId }` on
the sending socket only. The client clears its calling state on refusal.
Native calls have one server-owned room and no remote entry or second signaling path.

**Client.** The DM header call button (desktop `MainContent`, mobile
`MobileChatScreen`) becomes a join button when the DM's instance reports
people in its call (`voiceUsers` for the DM id, `isDmCallRunning`).
`joinDmCall` does what accepting a ring does: sets `activeDmCall`, sends
`dm_call_accept` and connects within the click. A call that is still ringing
has nobody seated, so the button still reads start there; the server turns that
start into a join. `dm_call_accepted`, `dm_call_ended` and `dm_call_rejected`
change the client's call state only when they name the call it holds
(`dmCallEventIsOurs`, comparing the native DM ID).
Every member of a DM hears each accept (late joins included) and the call's
end, and a member calling another DM, in another call, or in a voice channel
must stay where it is.

A refused `dm_call_accept` carries a code too, on the sending socket only:
`dm_call_not_found` when the call is gone by the time the accept arrives,
`not_dm_member`, or `validation_failed`, with the call id the client sent in
`dmChannelId`. A client that joined that call on its side (`joinDmCall`, the
incoming modal) leaves it again on `dm_call_not_found` or `not_dm_member`.

**Edge cases:**
- Starting a new call or joining a voice channel ends any other call the same caller still rings (`endRingingCallsPlacedBy`; the voice join seats the user first, so the end does not unbind the new session)
- Socket close during ringing → auto-cleanup
- A ring nobody answers is never declined by the client. The incoming card stays for the server's 60 seconds and then clears locally, so the history says `missed` and the account's other devices keep ringing until then
- Participants drop to 0 in active state → room destroyed, also after the last participant's grace expiry, room change or account deletion (`forceDisconnectUser`)
- `ready` does not report a ringing group call to a member who declined it, so a reload within the ring does not ring them again

---

## Native Call Credentials and Client Lifecycle

Call signaling uses the current native socket and `dmChannelId`. Both one-on-one
and group calls have one server-owned room; there is no second relay path,
late-bound conversation, peer sentinel or credential-bearing incoming event.

Only authenticated REST `POST /api/livekit/token` issues media credentials after
native DM membership/space permission checks. DM rooms are named
`dm-${dmChannelId}`; participant identity is `${userId}:${username}` from the
authenticated account, not caller-supplied identity/room fields. The private pair
key never becomes a room credential or client-visible routing reference.

Each incoming/active/outgoing slot carries the native DM ID. The primary API
and current socket own accept/reject/end and connection; stale slot fields cannot
select another endpoint, token or identity. `sendDmCallEnd` and
`handleDisconnectAction` retain the common hang-up path.

**Accepting (`acceptIncomingDmCall`):** Sets `activeDmCall` from the ring and clears `incomingCall` directly in the click handler. It does not wait for the server's `dm_call_accepted` response (races with `connectFn`'s async AudioContext resume). Starting, joining and accepting a call arm the microphone inside the tap (`preArmMicrophone`, see "Microphone pre-arm"). The desktop video button starts or joins the same call and turns the camera on once LiveKit has connected (`turnCameraOnInDmCall`).

**`dm_call_accepted` enters the call only for the caller** (the session with `outgoingCall`, when the event names that call). An acceptor entered it in the click. Being LiveKit-connected says nothing: a session sitting in a voice channel while the call was answered on another device stays out.

**Who answered.** `dm_call_accepted.answeredByUserId` is the authenticated native account ID. Clients stop their ring only when the event identifies their ringing DM and their account answered. Another member's group acceptance does not stop this user's ring, while acceptance in the user's other session does. Incoming payloads cannot supply the acceptance actor.

**One native call at a time.** The current server's voice/call handlers leave the previous room when joining another. Client state clears the mutually exclusive space/DM slot; a stale socket/session cannot tear down a newer connection.

**Passive ready handler:** On page refresh/restart, the ready payload includes active calls but the client does NOT auto-connect to LiveKit. Users must re-accept. This prevents identity slot wars when the same user has multiple sessions.

**A DM call has no `currentVoiceChannelId` (space↔DM are mutually exclusive).** Entering a space channel clears `activeDmCall` (`setCurrentVoiceChannel`); entering a DM call must clear `currentVoiceChannelId`. The latter is done by `clearSpaceVoiceForDmCall()` (`utils/voice.ts`), invoked synchronously at the top of `connect()` when `isDm`. Without it, `VoiceChannel` renders the occupant list for `currentVoiceChannelId` from the **live LiveKit participants**, so a lingering space `currentVoiceChannelId` maps the DM call's participants onto the old space channel — the caller/acceptor appears to still be sitting in it. The server already drops the user from the space room (`dm_call_start` / `dm_call_accept` → `leaveCurrentRoom` → `broadcastRoomLeave`), so this is a client-state fix; it also optimistically removes self from the old channel's `voiceUsers` for an immediate sidebar update. Regression test: `utils/clearSpaceVoiceForDmCall.test.ts`.

**Caller connect guard.** In `dm_call_accepted`, the caller connects to the DM room gated on `wasOutgoingCall` (only the initiating session ever sets `outgoingCall`) — **not** on `!isLiveKitConnected`. A caller already sitting in a space voice channel is LiveKit-connected; gating on that would skip the DM connect and strand them in the space channel. `connect()` de-dupes an already-connected same room, so `wasOutgoingCall` alone is sufficient.

**DM-call teardown is scoped to the named native DM (`teardownDmCall`).** An
end/rejection clears its own slots and disconnects LiveKit only when that DM is
active and no space voice channel has taken over. Canceling an unanswered call
locally or losing it to a rejection, timeout, correlated refusal or ready
snapshot also invalidates its pre-armed microphone request and stops an open
capture, unless an active or connecting voice room already owns it. That
ownership includes a LiveKit audio hold acquired before the context resumes
and the store reports `connecting`. Acceptance and switching to a space
channel hand off capture instead of releasing it.
After ending or declining a DM call, that same conversation's Start/Join/Accept
controls wait for the current socket to acknowledge processing the command
before letting a new attempt arm its microphone. Other conversations are
unaffected; see [WebSocket ordering](websocket.md).

### Native SoundController Identity

Sound self-checks use the authenticated native account ID, including during
teardown. The local user's own join/leave must not play another participant's cue;
there is no home-identity fallback or per-origin self lookup.

**Disconnect teardown:** `roomRef` is set to `null` before calling `destroyRoom()`. This prevents `ParticipantDisconnected` events (fired during teardown) from triggering `updateParticipants`, which would cause `user_leave` sounds for departing participants alongside the disconnect sound.

**Sound effects.** The full system-sound inventory and trigger map lives in
`docs/systems/sounds.md`. This includes the `stream_watch` data-channel
protocol used for viewer detection (mirroring the existing `deafen`
data-channel ping receiver in `handleDataReceived`).

---

## Voice Moderation

Three independent muting mechanisms:

### 1. User Self-Mute/Deafen
- Client toggles in `voiceStore`
- Broadcasts via `voice_status` WS event. Every control goes through `handleMuteAction` / `handleDeafenAction` (`utils/voiceActions.ts`): the desktop control bar, the channel sidebar, and through `toggleMuteFromControl` / `toggleDeafenFromControl` (which read the space restrictions with `getSpaceEnforcementState`) the mobile call screen, the mobile mini bar and the keybinds. The store's `toggleMic` / `toggleDeafen` alone change only local state
- If also space-muted, remains effectively muted

### 2. Space Mute/Deafen (moderator, persisted)
- Requires MUTE_MEMBERS / DEAFEN_MEMBERS permission
- Stored in `voice_restrictions` table (survives reconnect)
- In-memory: `spaceMutedUsers` / `spaceDeafenedUsers` sets (`"spaceId:userId"` keys)
- On voice_join: restrictions loaded from DB into memory
- Broadcasts `voice_space_muted` / `voice_space_deafened` to all space members
- **A bot seat is moderated per channel.** A bot sits in several channels at once, so a mute or deafen sent with `channelId` of one of its seats is stored per channel in `bot_seat_restrictions` (`channel_id`, `bot_id`, `restriction_type`), not in `voice_restrictions`. It is announced with `botSeat: true`, re-announced when the bot takes that seat again, listed in `space_voice_state` / `ready` as `spaceVoiceStates["spaceId:botId:channelId"]`, and shown like a person's moderator mute, in that channel only (`isVoiceFlagIn`, `utils/permissionMute.ts`). The rows go when the bot leaves the space or the channel is deleted. `voice_disconnect` with `channelId` takes the bot out of that seat only; bots are not moved. As for a person, the flag is honoured by the bot's client, not enforced at LiveKit.

### 3. Permission Mute (automatic, ephemeral)
- Triggered when user loses SPEAK permission (role update)
- `checkVoicePermissions(spaceId)` re-evaluates all users in space voice
- NOT persisted — derived from role permissions on demand
- Broadcasts `voice_permission_muted`
- **A bot seat (`bot_voice_join`) is judged per channel.** A bot sits in several channels of a space at once and SPEAK is computed per channel, so its flag is kept per seat (`botSeatPermissionMuted`, key `roomId:botId`), not per space. The event then carries `channelId`; `space_voice_state` / `ready` list it as `spaceVoiceStates["spaceId:botId:channelId"]`. A bot muted in one channel is not muted in its others; leaving the muted seat sends `muted: false` for that channel, and the space-wide flags of the bot are cleared only when its last seat in the space ends. The web client checks both keys through `isPermissionMutedIn` (`utils/permissionMute.ts`). A moderator's mute and deafen of a bot seat: section 2.

**Effective state:** `effectiveMuted = isMuted || spaceMuted || permissionMuted`

### 4. Listener-local mute and volume ("Mute User", the volume slider)
- Local to the listener, never sent to the server. `voiceStore.participantMutes` / `participantVolumes`, persisted.
- A person is keyed by user id: muted once, muted wherever you meet them.
- A bot can sit in several channels at once and each seat plays its own audio, so a bot is keyed per seat, `userId@channelId` (`utils/voiceLocalKeys.ts`, `voiceSeatKey`). Muting or turning down a bot in one channel leaves its other seats alone. Reads accept both keys, so a mute stored under the plain id before this existed still holds; unmuting a bot lifts both. Bot detection reads the open space's roster, then the voice participant's cached user.

### Move & Disconnect
- `voice_move`: Requires MOVE_MEMBERS and role hierarchy. Same space only; the target must be able to see and connect to the destination. The roster changes in one update; LiveKit reconnects separately.
- `voice_disconnect`: Requires DISCONNECT_MEMBERS. Full teardown.
- Space mute/deafen, move and disconnect of another member also require outranking them in the role hierarchy (permissions.md, "Role hierarchy"); a refusal is a WS `error` with `code: 'role_hierarchy'`.

### AFK moves

- The configured AFK voice channel denies `SPEAK` to everyone, including the space owner and all administrators. Channel settings show the permission locked off. Joining does not pre-arm the microphone, and the LiveKit token does not grant microphone publication. Saving the designation reconciles grants in the space's active LiveKit rooms; revocation also mutes any remaining microphone track. The socket announces the saved designation before emitting permission changes so clients report their current mute status. Clearing a restriction preserves the user's mute preference. If LiveKit synchronization fails, the API returns 503 and signaling and new tokens still enforce the saved designation. Saving the same designation again retries all active rooms, including the previous AFK room.
- The LiveKit reverse proxy must forward RoomService requests through the same `LIVEKIT_URL` path prefix as signaling. The bundled `/livekit/*` proxy already forwards both.
- Config lives on the space (`afkChannelId`, `afkTimeoutSeconds`; api.md, "Spaces"), set by MANAGE_SPACE; the client enforces it on itself (`hooks/useAfkVoiceMove.ts`, pure rules in `utils/afkMove.ts`).
- The server cannot see voice activity — audio stays inside LiveKit — so each connected client watches itself: while live in a space voice channel, silence longer than the timeout moves it to the configured channel through the ordinary join flow. Speaking, (un)muting, (un)deafening and joining all count as activity; the check runs every 10 s.
- No channel set, a deleted or converted channel, the AFK channel itself, a DM call and a disconnected client never move. The move needs no permission: it is the member moving themself.

---

## Screen Sharing

### Resolution & Framerate Options
```
Standard resolutions: 540, 720, 1080, 1440, 2160 (+ 'native')
Standard framerates: 30, 45, 60, 75, 90, 120
Width map: 540→960, 720→1280, 1080→1920, 1440→2560, 2160→3840
```

### VP9 Bitrate Matrix (kbps)
```
       30    45    60    75    90    120
540:  1500  2000  2500  2800  3200  4000
720:  3000  3500  4000  4500  5000  6000
1080: 6000  7000  8000  9000  10000 12000
1440: 10000 12000 14000 16000 18000 22000
2160: 20000 24000 28000 32000 38000 45000
```

### Config Object
```typescript
ScreenShareConfig {
  height: number | 'native',       // Resolution or capture at display res
  fps: number,                     // 30-120
  mode: 'gaming' | 'text',         // Content hint and degradation priority
  customBitrateKbps: number | null, // Admin override (if allowed)
  shareAudio: boolean,              // System audio loopback (see Platform Support below)
  forceSdr: boolean,                // Opt-in Windows HDR → SDR video conversion; default false
  codec: 'auto' | 'vp9' | 'h264' | 'h265' // Device-local preference, not the negotiated result
}
```

### Build Pipeline (`buildScreenShareOptions()`)
1. New profiles default to the Automatic 1080p60 target with an automatic bitrate. Automatic recommends H.264: HEVC-first is gated on identifying and safely recovering a first-publication codec failure. Saving the preset never changes Force SDR, the capture mode or system audio. Publication and live sender updates fit the request to local codec capabilities and the server's advertised codecs without rewriting stored choices. Only a manual, supported HEVC choice can select HEVC. If the server's list has no compatible entry, the app does not request a new video publication.
2. Resolve bitrate (permitted custom > host override > codec recommendation), scaling the recommendation or override to actual dimensions in native mode. VP9 and HEVC retain the existing matrix; H.264 has conservative higher recommendations, such as 10 vs 8 Mb/s at 1080p60. They are ceilings, not received-quality guarantees.
3. Clamp the primary and H.264 fallback to instance limits (minBitrateKbps, maxBitrateKbps).
4. VP9/H.264 choices retain a reduced-FPS/bitrate VP8 simulcast backup, paused by dynacast when unused. An HEVC choice instead uses full-FPS H.264 fallback with its own bitrate ceiling and forced codec regression, not permanent dual encoding.
   On desktop Chromium/Electron an H.264 or VP8 share also gets one lighter layer; see "Lighter layer" below.
5. Content hint: `'detail'` (text) or `'motion'` (gaming)
6. Degradation preference: preserve resolution for text, balanced for gaming

### Lighter layer (`utils/screenShareFallbackLayer.ts`)
A single-layer share leaves the SFU nothing smaller for a viewer whose downlink
cannot carry it, so the full stream congests the link that also carries voice.
`publishScreenShare` therefore publishes H.264/VP8 shares as two RID layers
(`simulcast: true`, `screenShareSimulcastLayers`): the full picture and a copy
at half size, at most 540 on the short side, at most 30 fps and at most the
smaller of 1.5 Mb/s and a quarter of the full bitrate. The SFU moves only the
constrained viewer down and back. The size comes from the captured track, not
the request; sources under 540 on the short side keep one layer.

- Not used for VP9, HEVC (single-codec regression), Android's MediaProjection
  path, Firefox or Safari. The SDK publishes a VP9 (or AV1) screen share as
  `L1T3`: three temporal layers of one picture size. The SFU can lower the frame
  rate for a constrained viewer but has no smaller picture to give, so a VP9
  share adapts less per viewer than an H.264 one.
- `applyOverdrive` re-derives the lighter layer when quality changes live. The
  VP8 backup codec stays single-layer (SDK rule).
- Viewers ask for twice the painted size of a share
  (`preferFullScreenShareLayer`), so only thumbnails settle for the lighter
  layer by choice.
- With two layers `encoderImplementation` lists one encoder per layer, lowest
  first; the software-H.264 warning looks at the full layer only.

### Frame rate governor (`utils/screenShareGovernor.ts`)
While a share is live its sender stats are read every 4 s. Three consecutive
reads with `qualityLimitationReason: 'cpu'` lower the live frame rate to 30,
then 20; 60 s without it raises one step, and that wait doubles (up to 15 min)
when a raise fails. Every sender now encoding the share counts: the primary and
an active fallback codec, which has its own sender on a cloned track and is the
only one left after an HEVC share regresses to H.264. Paused senders do not.
`voiceStore.screenShareFpsCap` carries the ceiling, applies
to capture and senders through the normal live-update path, keeps the chosen
bitrate, is never persisted and never rewrites `screenShareConfig`.

### Native Mode
- Captures at display's full resolution
- Snaps to nearest known tier for bitrate lookup
- Scales proportionally: `baseKbps * (capturedPixels / knownPixels) * (fps / knownFps)`

### Windows Force SDR

`forceSdr` is a device-local next-capture preference (introduced in voice settings schema 15),
default off and migrated to false when absent. The quality controls ask the
desktop capability rather than guessing from the OS name. Unsupported/older
hosts show the unavailable switch without overwriting a saved preference. A
saved Windows Force SDR choice now blocks sharing on a host without explicit
borderless support instead of silently starting ordinary capture. Non-Windows
capture is unchanged. The monitor's HDR setting is never changed.

For a supported attempt, main accepts the selected source with
`preselectScreenSource(id, shareAudio, { forceSdr: true })`, awaits Windows
borderless access before any display-media acquisition, and grants one focused
main-frame native start only after the same source is confirmed. Consent has
a separate 60-second bound; the 10-second first-frame timer does not run while
the user is answering it. Denial leaves capture/publication stopped and exposes
a translated permission retry where meaningful. Each retry revalidates the
source; the OS may retain its refusal instead of displaying a new dialog.
`stageScreenCapture({ forceSdr, signal })`
keeps the ordinary display-media/audio acquisition, then
`sdrScreenCapture.acquireSdrScreenCapture` replaces video only after a corrected
native first frame. Preview and publication use that same generated track;
original audio tracks retain their identity and no microphone is acquired by
the adapter. Failure stops every owned resource and reports an error, never
returns raw HDR video as a successful SDR capture. If a corrected track
later ends, the warning asks the user to reselect the same source with
Force SDR enabled instead of telling them to disable the preference.

Changing this preference while staging aborts/disposes the old preview and
takes a fresh authorized capture of its explicit tile. During publication the
switch is disabled with stop/restart-share copy; `screenShareSdr` records the
actual mode separately from the saved preference. No application restart is
needed. Setup close/cancel aborts pending first-frame/start replies and disarms
preselection; successful publication first relinquishes setup's abort ownership.

Staged/live quality changes reach the owning native session, not browser
constraints on the generated track. Its `getSettings()` reports the last
actually written dimensions (needed by source-native bitrate calculation) and
configured frame-rate ceiling, not measured capture FPS. Pending frames and
writer work are bounded, with VideoFrames closed after use. Explicit disposal,
direct local track.stop(), source/device errors, unpublish/reconnect ending and
room destruction all retire the native session; a temporary codec republish or
successful reconnect keeps it.

Native ownership is registered before publication negotiation, not only after
success. Room teardown can retire a pending share; after each publish await,
track liveness, room state and ownership are checked before adopting the share.
Cancellation rolls back any video/audio publication and never revives an ended
track. Setup generation checks keep a late result from erasing a reopened
preview, and unmount disarms in-flight source selection as well as its capture.

Desktop compatibility revocation unmounts the ordinary app, closing setup and
clearing local call/voice intent. The existing `useLiveKit` teardown invalidates
in-flight room negotiations, disconnects the room and releases microphone,
camera and native capture. API token acquisition and WS traffic also stop while
blocked. This updated-client lifecycle is not evidence that a legacy cached
bundle's independently valid LiveKit grant is revoked across server restart;
do not eject another valid browser/bot participant by user id to approximate it.

The native bridge, controlled-window proof and remaining HDR/ARM64/package
acceptance gates are documented in [desktop.md](desktop.md),
[desktop-security.md](desktop-security.md) and the 1.15.1 validation ledger.

### Codec and sender parameters
- `utils/screenShareCodec.ts` owns the automatic preset, three manual codec values, safe HEVC
  capability detection and effective local fallback. H.265 availability comes
  from WebRTC sender capabilities (`supportsH265` in LiveKit), not the user-agent
  or WebCodecs. Missing/failing capability APIs disable the HEVC pill and explain
   why. Voice settings schema 18 preserves valid codec preferences, normalizes
  invalid values to VP9, and fills missing config fields on hydration. A saved
  HEVC preference is never rewritten just because another device lacks support.
- H.265 is screen-share-only; cameras use H.264, or VP8 on Android (see "Camera codec").
  The Android app also shares its screen in VP8 whatever codec is chosen: its WebView has
  no software H.264 encoder. Chromium/driver selects the HEVC
  encoder: no native AMF/NVENC integration or unconditional hardware claim. Its
  H.264 backup uses `BackupCodecPolicy.REGRESSION` (2), not `SIMULCAST` or merely
  `PREFER_REGRESSION`: an incompatible subscriber makes the SFU regress the track
  for all viewers. Quality ceilings stay full because this replaces HEVC instead
  of supplementing it. A short negotiation transition may still occur; automatic
  return to HEVC when that viewer leaves is not promised. A locally unsupported
  saved HEVC choice publishes only H.264, without adding a VP8 parallel encoder.
- H.264 uses an SDP profile override only during its publish negotiation; the
  hook is removed in `finally` so later camera or microphone negotiations are
  unaffected. HEVC publication and its SDK-managed H.264 regression do not install
  this hook; a local effective H.264 publication follows the normal H.264 path.
- Selecting H.264 does not guarantee hardware encoding. The negotiated codec
  and `encoderImplementation` reported by WebRTC stats are shown in the
  connection inspector. If Chromium reports the OpenH264 software fallback,
  the publisher also receives a localized warning. Requested publication state
  is tracked separately from the codec confirmed by outbound stats, so codec
  changes can be serialized without presenting the requested value as a
  negotiated result. Stats inspection retries briefly while the sender or
  encoder implementation is still unavailable, for HEVC as for H.264. Cloned
  fallback tracks are mapped to their publication in shared stats and initial
  encoder inspection; paused senders are not mistaken for the active codec based
  on old cumulative byte counters. Missing implementation data remains unknown.
- Screen-share quality changes update the active fallback sender as well as
  the primary and LiveKit 2.23's cached publish/encoding options. The
  independent H.264 or reduced VP8 ceiling is applied before creation and
  on resize without mutating the primary's cached encoding; the pinned SDK
  otherwise uses that cached encoding for screen backups.
- Live republish compares the primary codec, backup codec and backup policy,
  not just the effective/observed codec. Switching an unavailable HEVC preference
  to explicit H.264 restores VP8/`SIMULCAST` even though both use H.264 locally;
  the reverse transition restores single-codec regression. Quality-only changes
  do not republish.
- Camera, screen-share video and its VP8 fallback publish at normal WebRTC
  priority (`low`); microphone audio keeps LiveKit's `high` priority so video
  yields to speech under contention. Sender updates reassert video priority and
  network priority only on encoding zero: Chromium rejects changing these on a
  non-first simulcast encoding, discarding the whole update. Bitrate/framerate
  ceilings still target the highest-quality encoding, not the low camera layer.
- Sender parameters set the chosen bitrate ceiling and framerate without
  bypassing congestion control. Application starts immediately, retries at bounded intervals until
  a real `RTCRtpSender` encoding is available, and always re-asserts the values
  at 5 seconds after Chromium's bandwidth estimate converges. The same bounded
  scheduler runs after LiveKit reconnects and screen-track restarts, where the
  sender may again be temporarily absent or expose a placeholder encoding.
  Capture constraints are applied once per scheduler run rather than on every
  sender retry. The non-standard
  `minBitrate` member was removed because Chromium discarded it during WebIDL
  dictionary conversion; it never enforced a bitrate floor.

### Instance-Level Limits (admin-configured)
- `allowedResolutions`, `allowedFramerates` (CSV in instance_settings)
- `maxResolution`, `maxFramerate`, `maxBitrateKbps`, `minBitrateKbps`
- `allowCustomBitrate` toggle
- `bitrateMatrixOverrides` (JSON sparse overrides)

**Whose limits apply.** The selected native server's `settingsStore.streamingLimits` governs the connected room. The existing primary API refreshes this one document; quality controls, labels, `buildScreenShareOptions`, native overdrive and the `useLiveKit` live-settings effect read it. A late refresh applies to the encoder without rewriting saved preferences. No secondary host-limit cache, credential resolver or relayed-token fallback remains.

**Effective config, never written back.** `effectiveScreenShareConfig(config, limits)` (`utils/screenShare.ts`, pure) fits the saved config to the host's limits at use time: nearest allowed height (a disallowed `'native'` becomes the highest allowed height, and only-native allowed gives `'native'`), nearest allowed frame rate, and the custom bitrate dropped where not allowed or clamped to the range. An empty allowlist leaves its value alone. `buildScreenShareOptions`, `resolveNativeOverdrive`, the highlighted pills and the stream tile label all use it. Nothing writes the fitted values into `screenShareConfig`: the saved choice is the user's, so a strict host (or a stricter home policy) caps this stream without lowering the next one. Only a click in the controls saves.

**Enforcement is client-side only.** LiveKit's `VideoGrant` has no bitrate, resolution or frame-rate field, and the publish goes from the client straight to the SFU without passing the Veyvox server, so no instance can enforce these caps on a modified client. The host's server takes part only when it issues the token. Server-side enforcement would need a LiveKit feature, not a Veyvox protocol change.

### Start flow — `ScreenShareSetup` (stage, then publish)

Every screen share starts from one screen, `ScreenShareSetup` (mounted once in `App.tsx`, opened through `screenShareSetupStore`). The control-bar button, the keybind, the mobile call screen and "Change stream" on the local tile all open it; nothing calls capture directly.

The pipeline in `utils/screenShare.ts` is **stage → publish**:

| Step | Function | What happens |
|------|----------|--------------|
| Stage | `stageScreenCapture()` | `getDisplayMedia()` with constraints built from `screenShareConfig`. Returns a live but **unpublished** `MediaStream`, previewed in the setup screen. Browsers open their native prompt here, so it must run inside a click. |
| Tune | `applyStagedCaptureConfig(stream)` | Re-applies resolution/frame rate/content hint to the staged track when the config changes. Local only, no SFU renegotiation — the reason quality can be adjusted after picking. |
| Publish | `publishScreenShare(room, stream, { sourceId, pickerMode })` | `publishTrack()` for the video track (source `ScreenShare`; codec, `screenShareEncoding`, dynacast-managed VP8 simulcast backup) and, when System Audio is on at Start, the audio track if present (source `ScreenShareAudio`; high-quality stereo music preset). Audio captured while the toggle is now off is not published: it is stopped where the desktop app can capture it again, and set aside elsewhere. Sets `isScreenSharing`, retries sender parameters until the sender is ready, and re-asserts them after bandwidth estimation converges. |
| Cancel | `stopStagedCapture(stream)` | Stops the staged tracks. Closing the setup screen never sends a frame. |

The card is a fixed, near-viewport `glass-modal` surface (viewport width minus 6 rem, capped at `max-w-6xl`, 88 % of the app-scaled height) so the layout never jumps with its content. Where the app lists sources, a segmented control under the header switches **Screens / Windows** (with a window search field on the Windows tab). Browsers and system-picker mode have no such control: their picker decides, and the stage reports what came back instead. The source area is a **stage**: the app's thumbnail grid, or in browsers and system-picker mode an empty stage (monitor illustration, "Choose screen" button) that becomes the full-size live preview once staged.

**What was captured.** The ready bar's kind and name come *only* from a tile the app enumerated and the user clicked (`isScreen` → "Screen" / "Window", plus the source name). Nothing is read off the captured track: `MediaTrackSettings.displaySurface` looks like the right source for this and is not — Firefox omits it, and Electron on a Wayland portal session reports `window` for a whole monitor — and Firefox's `track.label` names a monitor after picking a window there. A confidently wrong label is worse than none, so browser and portal captures show the plain "Ready to go live" and let the live preview, which is the ground truth everywhere, speak for itself.

**Phones** get `ScreenShareSheet` instead of the card, because there is no source to choose: a bottom sheet with a hint, the effective quality, the settings folded away, and one "Start stream" button that captures and publishes at once, right after the system's own question. Declining that question leaves the sheet open; closing it aborts a pending capture. `fitLimitsToDevice()` hides the resolutions and frame rates the phone cannot capture.

The quality panel is a **drawer** that slides in over the stage from the right with a scrim. It opens from the **Stream settings** button in the footer's action pill (icon + label, icon-only on phones, next to Cancel / Start) or from the footer summary line; its own close button, the scrim, and Escape (before the screen) close it. It starts collapsed on every open.

Source picking differs by platform, the rest of the screen is identical (drawer, summary + Cancel/Start in the footer):

- **Electron, current desktop:** the renderer lists sources up front via `getScreenSources()` (IPC `get-screen-sources`). Clicking a tile sends `preselectScreenSource(id, shareAudio, { forceSdr })` (IPC `screen-share-preselect`; old hosts ignore the optional argument) and then calls `getDisplayMedia()`; the main process's display-media handler answers from the preselection without prompting. Double-click on the staged tile starts.

  One source is staged on open without being asked, chosen by `pickAutoStageSource()` (`utils/screenShareSources.ts`): the source shared last time if it is still in the list, otherwise the machine's only screen, otherwise nothing. `voiceStore.lastScreenShareSourceId` is persisted and written on a successful **Start**, not on a pick, so a capture the user backed out of is not what comes up next time; a browser or portal capture has no id of ours and stores `null`. Screen ids (`screen:0:0`) survive a restart, window ids (`window:12345:0`) are session handles and stop matching, which is the fallback rather than a failure. A remembered window switches the grid to the Windows tab so the highlight sits where the preview does. Staging publishes nothing, so this costs the user only the preview being ready.
- **Electron, older desktop (no `getScreenSources`):** the "Choose" card calls `getDisplayMedia()`; the main process pushes its source list (`onScreenShareSources`) and the grid appears inline; a tile click answers the in-flight request with `selectScreenSource(id)`. Kept because the desktop app loads whatever web client its instance serves, so version skew in both directions is real.
- **Electron, system picker (`getScreenSharePickerMode()` → `'system'`, i.e. a Wayland session):** the compositor's screencast portal picks. Listing sources would open the portal on every open, so nothing is enumerated; the "Choose" card (hint: "Your system will ask…") calls `getDisplayMedia()`, the main process enumerates inside the request, the portal returns the single chosen screen or window, and main answers with it directly (no one-tile grid). The renderer sends `setScreenShareAudioPreference(shareAudio)` ahead of the request since no tile carries it. One source per share is inherent to the portal; there is no app-wide grant.
- **Browser:** the "Choose" card calls `getDisplayMedia()` and the browser's prompt does the picking. Chrome and Firefox show their "sharing" banner from this moment even though nothing is published until Start.

A `shareAudio` change after staging is honoured at Start where it can be: turned off, the staged audio is not published; turned on, the desktop app adds loopback audio right after Start when the capture came from a tile it listed in picker mode `'app'` (`canAddScreenShareAudioLater(selectedId, pickerMode)`). Only where that does not apply (browsers, system-picker and prompted desktop captures) does the screen show the re-pick note. `handleStart` passes the tile's id and the picker mode to `publishScreenShare` for that reason. Codec changes while live go through `republishScreenShare(room)`: the same `MediaStreamTrack` is unpublished and published again under the new options, so no re-capture and no second prompt. `handleScreenShareUnpublished` ignores the unpublish that this swap emits.

**Who broadcasts the stop.** `voice_status` is what carries `isScreenSharing` to clients that are not in the LiveKit room (`MobileSpacesScreen`, `MobileVoiceJoinSheet` read `wsStatus?.isScreenSharing`), so every stop has to emit it or a stale "sharing" indicator stays up. `stopScreenShare()` and `handleScreenShareUnpublished()` each call `broadcastVoiceStatus()` themselves rather than leaving it to their callers, which covers all four routes: the control-bar button, the stream-tile "Stop Streaming" item, `changeScreenShare()`, and the OS/browser stop bar arriving via `RoomEvent.LocalTrackUnpublished`. Callers must not repeat it.

Exactly one broadcast per stop. `unpublishTrack` emits `LocalTrackUnpublished` *synchronously*, so an explicit stop reaches `handleScreenShareUnpublished()` in the middle of `stopScreenShare()`; a `_stopping` flag makes the handler defer to the caller, the same way `_republishing` makes it ignore a codec swap. Unpublishing is per publication rather than per loop, so a throw on the video track cannot leave the screen-share audio published after `isScreenSharing` has already gone false. A republish whose fresh publish fails broadcasts too — the swap suppressed the handler and a publish that never landed emits no rollback event, so nothing else would. All three are pinned by `utils/screenShare.stopPaths.test.ts`.

`handleScreenShareUnpublished(room)` returns whether the share is over, and `useLiveKit` drops the local stream from the watched set on `LocalTrackUnpublished` only when it is. A republish (a codec swap, a full reconnect) keeps it, or your own tile would flicker until `LocalTrackPublished` puts it back.

**A share, not a publication.** `participants[].isScreenSharing` says whether a participant's share is live, and a republish of the same share does not end it. Every consumer (the stream tiles, the `stream_started` / `stream_ended` cues, the sharer's watcher set in `SoundController`) reads that one field, and `updateParticipants` fills it from the authority each side has:

- **Our own share** (`isLocal`): `voiceStore.isScreenSharing`, the lifecycle `utils/screenShare.ts` keeps. It turns true once `publishScreenShare` has published, stays true through a republish of the same share, and turns false on `stopScreenShare`, `handleScreenShareUnpublished` (OS stop bar, source ended), a republish whose fresh publish fails, or a full reconnect that did not bring the share back. `updateParticipants` re-runs when it changes. `connect()` clears it (and `isCameraOn`) before the first participant update of a new room, since nothing is published there yet. Two things republish a share:
  - Our codec swap, `republishScreenShare`: its unpublish runs under `_republishing`.
  - A full LiveKit reconnect. livekit-client (2.22.3, `Room.handleSignalRestarted` → `LocalParticipant.republishAllTracks`) unpublishes every local track while the room is `Reconnecting`, publishes the same tracks again, and only then goes `Connected`; a republish that throws is logged and the room goes `Connected` anyway, a restart that fails ends in `Disconnected`. A screen-share unpublish seen while `Reconnecting` therefore only records the room (`_reconnectingRoom`). `settleScreenShareAfterReconnect(room)`, called by `useLiveKit` on `Connected` and on `Disconnected`, ends the share with its usual broadcast when no `ScreenShare` publication came back, and turns the System Audio switch off when the audio did not come back. A source that ends during a reconnect is caught the same way: nothing publishes it again.
- **A remote share**: a `ScreenShare` publication exists (subscribed or not), or the sharer announced a republish and the tracker below is bridging its gap.

So the sharer hears no `stream_ended` / `stream_started` for its own codec change, and its watcher set is not cleared: `SoundController` clears it only when the sharer's own share really starts or ends. Viewers who resume after the republish stay in it, and their later "Stop Watching" plays `stream_user_left` as usual. Mixed versions: a viewer older than `stream_republish` loses the stream at the republish without sending `watching: false` (automatic teardowns never ping, see `docs/systems/sounds.md`), so it stays in the sharer's set until it watches and stops again or leaves; the only effect is a missing `stream_user_joined` when it clicks Watch again.

**Viewers across a republish.** A viewer sees a republish as one publication removed and another added, the same shape as a share ending and a new one starting. Before it unpublishes, `republishScreenShare` sends `{ type: 'stream_republish' }` on the reliable data channel (wire format in `utils/streamWatchProtocol.ts`, listed with `stream_watch` in `docs/systems/sounds.md`). A send failure is logged and the swap goes ahead. The viewer side is `StreamRepublishTracker` (`utils/streamRepublish.ts`), keyed by the sharer's LiveKit identity. There is one per room, created in `connect()` and kept in a module-level `WeakMap<Room, StreamRepublishTracker>`: the room's event handlers use their own room's tracker, and `updateParticipants` looks up the current room's. The remote-track handlers (`TrackPublished`, `TrackUnpublished`, `ParticipantDisconnected`, `DataReceived`) act only while their room is `roomRef.current`, so a replaced room's teardown events cannot end, bridge or cancel a share in the room the user is now in.

| Viewer event | Tracker | Effect |
|---|---|---|
| `stream_republish` received | `announced` (window starts) | none yet |
| `TrackUnpublished` (ScreenShare) while announced | `bridging` (window restarts) | the watch, stream volume and stream mute are kept; `updateParticipants` keeps `isScreenSharing` true for the sharer, so the tile stays and no `stream_ended` / `stream_started` cue fires |
| `TrackUnpublished` (ScreenShare) with no announcement | none | the share ends: unwatch, clear volume and mute, as before the message existed |
| another `stream_republish` while bridging (codec toggled again before the new track arrived) | stays `bridging`, window restarts, the further republish is remembered | none yet |
| `TrackPublished` (ScreenShare) while bridging | cleared, or back to `announced` when a further republish was remembered | subscribed when the viewer is watching; the `ScreenShareAudio` that follows is subscribed by the existing watch-state branch |
| `STREAM_REPUBLISH_WINDOW_MS` (15 s) passes while bridging | cleared | the share ends, with its `stream_ended` cue |
| the window passes while only announced, or a new publication arrives first | cleared | nothing |
| `ParticipantDisconnected` while bridging | cleared | the share ends |

The window is 15 s because livekit-client fails a publication the server has not accepted within 10 s. A republish that fails therefore leaves viewers with a stalled tile for up to 15 s before the share ends.

Only a removal that follows the announcement bridges, which keeps mixed versions safe. An older viewer does not recognise the message (it matches neither `stream_watch` nor `deafen`) and loses the stream as before. A newer viewer watching an older sharer never gets an announcement, so every removal ends the share. If the announcement arrives after the removal (the data channel and the signal channel are separate paths), the share has already ended and the late announcement lapses with its window. The viewer is not re-subscribed and no state is left stuck. The resume sends no `stream_watch` ping, so the viewer plays no cue of its own.

**Viewers across a full reconnect.** A full LiveKit reconnect cannot be bridged that way. livekit-client (2.22.3) replaces the reconnecting participant on the server, so every other client sees the sharer leave (each publication removed, then `ParticipantDisconnected`) and join again, and on its own side `Room.handleRestarting` drops every remote participant before the room goes `Reconnecting`. The connection is already gone when this starts, so nothing can be announced first. Viewers remember instead: `StreamResumeMemory` (`utils/streamResume.ts`, one per room like the republish tracker, in the module-level `_resumeMemories`), keyed by the sharer's LiveKit identity, which survives the reconnect.

| Event on the viewer | Memory | Effect |
|---|---|---|
| `TrackUnpublished` (ScreenShare) not bridged, or the sharer leaving while bridged, and the viewer was watching | remembered for `STREAM_RESUME_WINDOW_MS` (15 s) with its stream volume and mute | the share ends as before (`stream_ended`, watch dropped) |
| `stream_stop` from the sharer, before or after the removal | forgotten, or the removal that follows is not remembered | none |
| `stream_resume` from the sharer while remembered | waits for the publication | once the sharer has a ScreenShare publication (now or on `TrackPublished`): watch, volume and mute restored, subscribed, `stream_watch { watching: true }` sent so the sharer's watcher set has the viewer again. No viewer cue |
| the viewer's own room goes `Reconnecting` | windows wait (`hold`) | none |
| the viewer's own room is `Connected` after that | every remembered share waits for its publication, whatever the sharer runs | as for `stream_resume`; publications already in the room are resumed at once, later ones on `TrackPublished` |
| the window passes, or the room goes away | forgotten | none |

The sharer sends `stream_resume` from `settleScreenShareAfterReconnect` when its full reconnect published the share again and the room is `Connected`, and `stream_stop` whenever its share ends for good (`stopScreenShare`, before unpublishing and without waiting for the data channel; `endLocalShare`; a failed republish). On its own side a `ParticipantDisconnected` while its room is not `Connected` may be the reconnect's own unwind, so the viewer is not evicted from the watcher set then. Every return to `Connected` runs `retainWatchers`, which keeps only the viewers present: a viewer gone after a full reconnect, or one that really left during a signal resume (livekit-client's signal is live again before the room is `Connected`), plays `stream_user_left` then. A full reconnect that starts straight from `Connected` (no signal resume tried first) is not told apart: its viewers are evicted with the cue and come back with `stream_user_joined` when they resume.

Mixed versions: an older sharer sends neither signal, so its viewers forget the share after the window and only their own full reconnect inside it resumes the watch. An older viewer ignores both and loses the share as before. A viewer that stopped watching is not remembered, and a new share started without a reconnect is never watched unasked.

Stream state uses the native account ID from the LiveKit participant identity, consistently with `updateParticipants` and `StreamTile`. It does not project a foreign ID through DM membership. Track-unpublish/disconnect ordering must still release the share even after the participant leaves the displayed list.

`StreamQualityControls` is the shared quality panel (resolution, frame rate, content mode, codec, bitrate, system audio; it shows the effective config and saves only on click); `ScreenShareSetup` and `ScreenShareSettingsPopover` both render it.

### Control-bar entry point (`VoiceControlBar`, `VoiceControls`)

The screen-share button is the **only** control-bar entry to screen sharing and its settings; there is no separate "video quality" button. Its behaviour depends on `voiceStore.isScreenSharing`:

| State | Click |
|-------|-------|
| Not sharing | `handleScreenShareAction()` → `openScreenShareSetup()` → the setup screen above |
| Sharing | Toggles `ScreenShareSettingsPopover` anchored to the button, rendered with `onStopSharing` |

`ScreenShareSettingsPopover` takes an optional `onStopSharing` callback. When present it appends a full-width `bg-accent-rose` "Stop Sharing" button below the stats footer; the control bars pass it (they have no other stop control), while the local `StreamTile` context menu omits it because it already carries its own "Stop Streaming" item. Quality changes made from the popover apply mid-stream through the `screenShareConfig` effect in `useLiveKit` (constraints + overdrive re-applied; a codec change republishes).

Both control bars close the menu whenever `isScreenSharing` drops to `false`, so a share ended elsewhere (the OS "Stop sharing" bar, `handleScreenShareUnpublished`, the keybind) never leaves a stale popover anchored to the button. The popover's click-outside listener ignores `mousedown` on its own anchor; the anchor's click handler is the sole owner of the open/close toggle (`ConnectionInfoPopover` follows the same contract).

### System Audio Loopback (`shareAudio`)

The "System audio" toggle in the quality panel adds an audio track to the screen-share publication. `stageScreenCapture` calls `navigator.mediaDevices.getDisplayMedia` directly (not through LiveKit) with constraints from `buildCaptureConstraints`, which include `restrictOwnAudio: true` when the toggle is on and `audio: false` when it is off. In Electron, the `setDisplayMediaRequestHandler` callback (`packages/desktop/src/main.ts`) returns `audio: 'loopback'` to opt into Chromium's system-audio loopback path.

Electron 43.4+ honors `restrictOwnAudio` in this custom-handler path: when the renderer sent it, the handler's `'loopback'` becomes Chromium's `loopbackWithoutChrome`, which leaves Veyvox's own playback out ([electron/electron#52427](https://github.com/electron/electron/issues/52427), fixed by [#52455](https://github.com/electron/electron/pull/52455), backported to 43.4.0 in [#52533](https://github.com/electron/electron/pull/52533)). Blink only sends the constraint where `media::IsRestrictOwnAudioSupported()` holds (`media/base/media_switches.cc` and `third_party/blink/renderer/modules/mediastream/user_media_request.cc`, Chromium 150). Elsewhere it is dropped without an error and the capture is the whole output mix, the voice chat included, so viewers hear themselves:

| OS build | Veyvox's own playback in System Audio | Why |
|---|---|---|
| Windows 11 (build 22000+) | left out (`excluded`) | WASAPI process loopback excluding the audio-service process tree. Chromium gates it on `base::win::Version::WIN11` |
| Windows 10, any build (22H2 is 19045), and Server 2022 (20348) | included (`included`) | below the WIN11 gate. The OS API is documented from build 20348, but Chromium does not use it there, and no feature flag lifts the gate |
| macOS 14.2+ | left out (`excluded`) | CoreAudio Tap excluding the audio-service process |
| macOS 13.0 to 14.1 | included (`included`) | ScreenCaptureKit loopback; the constraint needs CoreAudio Tap and is dropped |
| macOS 12 and earlier | no system audio (`unavailable`) | no loopback source |
| Linux with PipeWire and `@vencord/venmic`, web client that opens the source | left out (`excluded`) | not Chromium's loopback: the desktop app builds the capture itself, see "Linux system-audio source" below |
| Linux without PipeWire (PulseAudio only), without the module, in a Flatpak, or with a web client from before the source | included (`included`) | monitor of the default PulseAudio sink, no exclusion |

`loopbackWithMute` is no alternative: it mutes the sharer's own output for the duration and still captures the whole mix. Forcing `'loopbackWithoutChrome'` from the handler on Windows 10 is not done: the id is undocumented, Windows 10 is below Microsoft's documented minimum for exclude-mode process loopback, and a failed activation could break System Audio for every Windows 10 user.

The desktop app's main process classifies the machine with `ownAudioInSystemAudio(platform, systemVersion)` (`packages/desktop/src/systemAudioCapability.ts`, the table above as code) and the renderer reads it through `getSystemAudioCapability()` (desktop.md, "System audio and Veyvox's own playback"). `StreamQualityControls` shows the result under the System Audio switch through `systemAudioNote(platform, capability, checked)` (`utils/systemAudioNote.ts`): `included` and `unavailable` are an amber warning shown whether the switch is on or off, so it is read before System Audio is turned on; `excluded` is a quiet line shown once it is on. A desktop build without the method, an unreadable version (`unknown`) and a browser keep the earlier per-platform notes, shown once the switch is on.

Own-audio exclusion applies to all audio played by Veyvox, including remote voices, notification sounds, and in-app YouTube, Vimeo, or Spotify embeds. Where it applies (Windows 11, macOS 14.2+), viewers no longer hear those embeds through a system-audio share, unlike in Veyvox 1.1.2; play the media in a separate application when its audio needs to be shared.

**Linux system-audio source (#358).** On Linux the loopback is the monitor of the whole mix, so Veyvox's own voices would reach the viewers. Where PipeWire runs and `@vencord/venmic` (optional dependency, Linux only, MPL-2.0, prebuilt for x64 and arm64) loads, the desktop app builds the capture itself instead of using Chromium's `audio: 'loopback'`: `packages/desktop/src/systemAudio.ts` calls `PatchBay.link({ exclude, only_speakers: true, ignore_devices: true })`, which routes every playback stream except Veyvox's into a virtual PipeWire source named `vencord-screen-share`. The addon defaults `only_default_speakers` to true when it is not passed, so, as with the loopback (the monitor of the default sink), only playback going to the default output device is captured. `exclude` lists the pid of every Electron process (`app.getAppMetrics()`) and the binary name (`application.process.binary`); either alone matches the audio-service stream, the second also covers a sandboxed process that reports a pid from its own namespace. The renderer (`utils/systemAudioSource.ts`, `acquireAppExcludedSystemAudio()`) calls the `startSystemAudio` bridge method, waits for the device to appear in `enumerateDevices()`, opens it with `getUserMedia` (echo cancellation, noise suppression and gain control off) and puts that track in the staged capture in place of the loopback track (`stageScreenCapture`) or returns it for a mid-stream toggle (`acquireScreenShareAudio`). The link is shared by every capture that holds it (a counter in `systemAudioSource.ts`: the first one starts it, the last one to stop, by any path that stops a capture track, calls `stopSystemAudio` and unlinks), so the setup screen discarding one preview never removes the source another reads; the main process also unlinks when the window is reloaded or navigates away (on `did-navigate`, or `did-fail-load` for the main frame, so a navigation that `will-navigate` refuses or that becomes a download leaves a running share alone), when the renderer crashes, and when the window closes or the app quits. The source is not offered in a Flatpak (`FLATPAK_ID` set; its PipeWire access is unchecked), where the Chromium loopback stays. The device is hidden from the microphone list and ignored by the hot-plug handler (`isAppSystemAudioSource`). When the source cannot be built (no PipeWire, module missing, link refused) `acquireAppExcludedSystemAudio()` returns `null` and the share keeps the loopback capture. `get-system-audio-capability` answers `excluded` while the source is available to a web client that says it opens the source (`getSystemAudioCapability(true)`, see `canOpenAppSystemAudioSource()`), so the stream settings do not warn; a web client from before the source keeps the loopback and is told `included`. If the source then fails at share time, the share falls back to the loopback and carries Veyvox's playback although the note said otherwise. While a share with system audio runs, `vencord-screen-share` shows up as an input device in other applications.

**External audio routing.** A third-party audio router can replay call audio through a different process, outside Veyvox's own-audio exclusion. If viewers still hear themselves, check this route as well as the capture settings. On macOS with SoundSource, add Veyvox to **Settings → Audio → Excluded Applications** to bypass SoundSource processing of Veyvox; see the [SoundSource manual](https://rogueamoeba.com/support/manuals/soundsource/?page=settings). Own-audio exclusion does not guarantee removal of copies replayed by external audio routers.

| Platform | Mechanism | Notes |
|----------|-----------|-------|
| Browser (Chrome/Edge) | `getDisplayMedia({ audio: true })` | Tab/window/system audio per the user's pick |
| Electron / Windows | Chromium WASAPI loopback | Works out of the box; Veyvox left out only on Windows 11 (table above) |
| Electron / macOS 13+ | ScreenCaptureKit, CoreAudio Tap (Catap) from 14.2 | Requires `NSAudioCaptureUsageDescription` (set by `packages/desktop/electron-builder.yml#mac.extendInfo`) |
| Electron / Linux | PipeWire virtual source without Veyvox (`systemAudio.ts`, above); otherwise PulseAudio loopback | **Requires** the `PulseaudioLoopbackForScreenShare` Chromium feature flag, enabled at startup in `main.ts` for Linux. Works on PulseAudio and on PipeWire systems with the `pipewire-pulse` compat layer. PipeWire-only systems without pulse compat will fail. |

**Changing the toggle mid-stream.** `syncScreenShareAudio(room)` (`utils/screenShare.ts`) makes the `ScreenShareAudio` publication follow `screenShareConfig.shareAudio`. The `screenShareConfig` effect in `useLiveKit` calls it first on every config change while sharing, on the same serialized chain as the other live updates. The video publication is never touched, so the stream does not restart. Its state is `voiceStore.screenShareAudio` (not persisted, null while not sharing):

| State | Meaning | Toggle on | Toggle off |
|-------|---------|-----------|------------|
| `published` | audio track on the publication | nothing to do | unpublish; on the desktop app the track is stopped → `acquirable`, elsewhere it is set aside → `held` |
| `held` | browser or portal capture withdrawn by the toggle: still captured, sent nowhere | publish the set-aside track → `published` | nothing to do |
| `acquirable` | nothing captured; desktop app, source listed by the app (picker mode `'app'`) | `acquiring`: `preselectScreenSource(sourceId, true)`, a second `getDisplayMedia` answered by the main process without a picker, its video track stopped at once, its loopback audio published → `published` | nothing to do |
| `acquiring` | that second capture is in flight, bounded by `SCREEN_SHARE_AUDIO_CAPTURE_TIMEOUT_MS` (10 s) | switch shows on, disabled, with "Adding system audio…" | a capture that lands after the toggle went off is stopped on the desktop app; one that lands after the share ended, or after the timeout, is stopped |
| `unavailable` | nothing captured and no silent way to add it | switch disabled, with "can only be added when a stream starts" | nothing to do |

The desktop app stops the track on "off" because it can capture loopback audio again without a prompt, so the OS capture indicator goes away; browsers grant audio only together with a capture's own prompt (`getDisplayMedia` has no audio-only form), so there the track is kept aside to make "on" possible again. System-picker (Wayland portal, or a session guessed to be one) and prompted (older desktop) captures would open the picker again, so those shares are `unavailable` when they have no audio. Turning audio off always works on every platform. While a share is live the switch shows what the share sends (`systemAudioSwitch()` in `StreamQualityControls.tsx`), not the preference, so a browser capture whose picker had audio unticked reads off. If adding audio fails or times out, the preference goes back to off and a toast says so.

**The audio ends with the share.** Every end of a share (`stopScreenShare`, `handleScreenShareUnpublished(room)`, a failed republish) goes through `endScreenShareAudio(room)`, which unpublishes and stops the `ScreenShareAudio` publication whatever captured it and stops a set-aside track. `handleScreenShareUnpublished` takes the room for this reason: when the video ends by itself (the shared window closes, a display is unplugged) livekit-client unpublishes only the ended video, and audio added mid-stream comes from a second capture that does not end with it. `LocalTrackUnpublished` for `ScreenShareAudio` that does not come from these paths (livekit-client unpublishing an audio track whose source ended) goes to `handleScreenShareAudioUnpublished(room)`, so the switch never reads on while nothing is sent; during a full reconnect it defers to `settleScreenShareAfterReconnect`.

Viewers: `TrackPublished` subscribes a `ScreenShareAudio` publication when the viewer is already watching that participant's stream (`watchingStreams`), since the watch click only subscribed what existed then. `TrackUnpublished` of the audio needs nothing special: `updateParticipants` drops `screenAudioTrack` and `GlobalAudioRenderer` stops playing it.

**Failure handling.** When loopback is not supported, Chromium rejects the entire `getDisplayMedia` request — the source-picker selection has already been consumed, so silently retrying without audio would re-prompt the picker. `stageScreenCapture` (`utils/screenShare.ts`) instead surfaces a warning toast directing the user to turn off system audio if their system does not support loopback. We do **not** auto-mutate the user's `shareAudio` preference.

---

## Video From Others (receive policy)

Rooms connect with `autoSubscribe: false`; `subscribeIfWanted()`
(`utils/receivePolicy.ts`) is the one place that asks for a remote track. The
join loop, `TrackPublished`, the watch actions and a resumed watch all use it:

| Track | Received when |
|---|---|
| Microphone | always |
| Camera | not in `unwatchedCameras`, and the mode is not Audio only |
| Screen share video | in `watchingStreams`, and the mode is not Audio only |
| Screen share audio | in `watchingStreams` |

The store changes first and the subscription follows, so a camera that is turned
off and on (a new publication) stays off for a viewer who stopped watching it.

`receiveVideoMode` (Voice settings → "Video from others", persisted, per client)
is `normal`, `saver` or `audio`. **Data saver** caps cameras with
`setVideoQuality(LOW)`; adaptive stream still asks for less when the tile is
smaller. Shares are not capped, since text in them would become unreadable.
**Audio only** unsubscribes every camera and share video; a watched share stays
watched, its sound goes on, and its tile says that the video is off. A change
applies to the running call (`applyReceivePolicy(room)`), and returning to Normal
restores exactly what was watched. The mode adds no timer: it acts on
publications and on the setting only.

---

## Voice Grid Tiles

`deriveGridTiles(participants)` (`hooks/useLiveKit.ts`) turns the participant list into the tiles `VoiceGrid` renders, on desktop and mobile alike. Every participant gets one tile, keyed by LiveKit identity (`VoiceUser`), and every live share one more, keyed `${identity}:stream` (`StreamTile`), with one exception:

| Participant | Tiles |
|---|---|
| Not sharing | own tile (avatar or camera) |
| Sharing, camera off | stream tile only, `representsParticipant: true` |
| Sharing, camera on | own tile (camera) + stream tile, `representsParticipant: false` |

The camera test is `participant.isCameraOn` (a camera publication is enabled), not a live video track: the count does not flap while a camera subscribes, and a camera the viewer chose not to watch keeps its tile, which is where "Watch Camera" lives. The rule is the same for our own tile and for remote participants.

**A stream tile that stands for its sharer** carries what their own tile would have shown:

- **Speaking ring.** The tile's `ring-[3px] ring-status-online` (not edge-to-edge in fullscreen, like `VoiceUser`), and on the "Watch Stream" placeholder the pulsing ring around the avatar.
- **Voice badges.** `VoiceStatusBadges` / `useVoiceStatusBadges` (`components/voice/VoiceStatusBadges.tsx`), the same component `VoiceUser` renders: mic off and deafened (amber when the space enforces them, rose otherwise), camera (never on a merged tile, whose camera is off by definition) and locally muted. Over the video they sit at the right of the bottom caption, as on `VoiceUser`. The placeholder hides that caption so it never covers the Watch button, so there they join the top status row (`stream-tile-voice-badges`).
- **Context menu.** `buildParticipantMenuItems(userId, channelId)` (`voiceMenuItems.tsx`, also what `VoiceUser` opens): moderation, Mute User and user volume, then a separator, then the stream items. Same conditions as `VoiceUser`: a remote participant, inside a voice channel. On our own merged tile the menu stays the own-stream one (Stop / Change / Quality); our own tile never had a menu.

**Focus follows the person.** `findFocusedTile(tiles, focusedParticipantId)` also resolves a participant's own key to the stream tile standing for them, and `VoiceGrid` rewrites `focusedParticipantId` to that tile's key: someone focused who starts sharing with the camera off stays focused, now on their stream. A focused merged tile stays focused while not watched (its placeholder, large, with the Watch button), as their own tile would. A stream tile beside a camera tile keeps the older rule: focus is dropped once its video is not live. A focused stream tile that disappears (the share ended) drops the focus.

---

## Own View (hiding yourself)

The eye button in `VoiceControlBar` (`OwnViewControl`) opens a menu that hides the user's own tiles from **their own** screen. A hidden tile leaves the grid; it is never replaced by a placeholder. Nothing is unpublished, muted or sent: the other participants see no difference.

| Choice | Effect | Greyed out when |
|--------|--------|-----------------|
| Hide my tile | The tile with the user's avatar or camera goes. Their screen share keeps its tile | never |
| Hide my screen share tile | The tile of the user's own share goes | not sharing |
| Remember for next time | Keeps the choices for the next calls | never |

**State.** `voiceStore.ownViewHidden` (`{ tile, screen }`) and `ownViewRemembered` (default `false`). Without "remember", leaving voice clears the choices: `leaveVoice`, `handleForceDisconnect`, `resetSession`, and `setActiveDmCall(null)` while a DM call is active, since hanging up a DM call does not go through `leaveVoice`. Moving between channels keeps them, including a moderator move, which passes through `setCurrentVoiceChannel(null)`. With it, they are persisted on the device; `partialize` writes the choices only while "remember" is on.

**Rendering.** `deriveGridTiles(participants, hidden)` leaves the hidden tiles out (matched on `isLocal`); `VoiceGrid` passes the choices only with `applyOwnView`, which `MainContent` sets. The mobile call screen has no control for it, so it does not set the prop and always shows everything. The tile that stands for a sharer with the camera off (`representsParticipant`) follows both choices: hiding the share gives the user their own tile back, hiding the own tile leaves a plain stream tile. `PictureInPicture` picks media, not tiles, so it takes the media of the hidden tiles out of the local participant first (`maskOwnMedia`): a hidden camera does not come back in the floating window.

**While the own share is hidden**, what only its tile offers is out of reach until it is shown again: "Change stream" and the stream health warning. Stopping the share and its quality settings stay in the control bar.

---

## Mobile Voice Rendering

Mobile (`MobileVoiceFullScreen`) renders the **same** `VoiceGrid` component as desktop. There is no mobile-specific tile component — the rendering, attach/detach, adaptive-stream subscription, focused-publisher layout, and context menus all come from the shared `VoiceGrid` / `VoiceUser` / `StreamTile` pipeline. The only mobile-specific addition is auto-focus on the first live screen-share publication (so phone users don't have to discover tap-to-focus).

See `docs/systems/mobile-ui.md` → "MobileVoiceFullScreen" for the auto-focus state machine, control-bar wiring, and layout sizing.

**Why the shared component path matters.**

- Local camera preview: `VoiceUser` attaches the local participant's `videoTrack` to a `<video muted>`. Mobile gets the self-preview "for free".
- Remote cameras: `Track.attach(videoEl)` registers the element with LiveKit's `RemoteVideoTrack` adaptive-stream observer, so the SFU automatically picks the appropriate simulcast layer based on the painted tile size on the phone. No mobile-specific bitrate clamp is needed.
- Screen-share: `StreamTile` lazily subscribes via `setStreamSubscription` only after the user taps "Watch Stream" (or auto-focus does so on mobile, which currently still requires the user to tap the in-tile "Watch Stream" CTA — auto-focus only sets the focused publisher; it does not auto-subscribe to bandwidth-heavy screen-share tracks).
- Mute / deafen / speaking-ring overlays, watch/unwatch controls, local mute, volume sliders — identical between mobile and desktop.

**Screen-share button wiring on mobile.** `MobileVoiceFullScreen`'s screen-share button calls `handleScreenShareAction()` from `utils/voiceActions`, **not** `voiceStore.toggleScreenShare`. The store action only flips the `isScreenSharing` boolean and never captures anything. The canonical `handleScreenShareAction` is shared with desktop's `VoiceControlBar` and the keybind manager; idle it opens `ScreenShareSetup`, live it calls `stopScreenShare(room)`, which broadcasts the new voice status itself. iOS Safari does not support `getDisplayMedia` (the call rejects); this is a platform limitation. Android Chrome supports it and works.

---

## Call Layouts and Tile Arrangement

On desktop the user picks how the tiles are laid out (`VoiceLayoutButton`, in the voice header of a channel and of a DM call) and moves them by drag and drop. All of it is local to their own screen: nothing is sent, and nobody else's view changes.

| `voiceStore.voiceLayout` | Layout |
|---|---|
| `stage` (default) | The tiles on the stage large, the others in a strip below (`VoiceStage` + `MembersStrip`) |
| `stage-side` | The same with the strip on the right |
| `grid` | Every tile the same size (`TileGrid`) |

Clicking a tile still focuses it (`focusedParticipantId`), which covers whichever layout is chosen; leaving the focused view returns to it. On a stage layout a button inside a tile ("Watch Stream") does not focus the tile, so several streams can be watched side by side. The focused view keeps its strip at the bottom in every layout.

**State.** `voiceLayout` is persisted. `tileArrangement` (`tileOrder`, `stagedTiles`) is not: tile keys are built on LiveKit identities and only mean something inside one room, so it is cleared wherever `focusedParticipantId` is, and when the channel or DM call changes. `utils/tileArrangement.ts` holds the rules, as pure functions over the derived tiles:

- With no order recorded, tiles keep the room's order. A tile the order does not name goes last, or beside its participant's other tile when that one is placed, so a share that starts stays with its sharer.
- `stagedTiles: null` means the user has not picked: the stage holds the first three of screen shares, then cameras, then everyone else. After the first move, newcomers go to the strip. `[]` is a stage the user emptied, which shows a hint; a pick whose tiles have all left falls back to the default.
- A participant whose picked share ends keeps the spot with their own tile.

**Drag and drop** (`hooks/useTileDrag.ts`) is native HTML5 with a private data type, so the composer and the file drop zones ignore a dragged tile. Dropping a tile on another swaps their places; between the stage and the strip, or with the focused tile, they trade sizes too. Dropping on the stage or the strip itself moves the tile there. On a stage layout every tile's context menu offers the same move, the local user's included.

`VoiceGrid` does all this only with `arrangeable`, which the desktop hosts pass. `MobileVoiceFullScreen` does not: it has no layout button, and native drag and drop does not work by touch.

---

## Call Layouts and Tile Arrangement

On desktop the user picks how the tiles are laid out (`VoiceLayoutButton`, in the voice header of a channel and of a DM call) and moves them by drag and drop. All of it is local to their own screen: nothing is sent, and nobody else's view changes.

| `voiceStore.voiceLayout` | Layout |
|---|---|
| `grid` (default) | Every tile the same size (`TileGrid`) |
| `stage` | The tiles on the stage large, the others in a strip below (`VoiceStage` + `MembersStrip`) |
| `stage-side` | The same with the strip on the right |

Clicking a tile still focuses it (`focusedParticipantId`), which covers whichever layout is chosen; leaving the focused view returns to it. On a stage layout a button inside a tile ("Watch Stream") does not focus the tile, so several streams can be watched side by side. The focused view keeps its strip at the bottom in every layout.

**State.** `voiceLayout` is persisted. `tileArrangement` (`tileOrder`, `stagedTiles`) is not: tile keys are built on LiveKit identities and only mean something inside one room, so it is cleared wherever `focusedParticipantId` is, and when the channel or DM call changes. `utils/tileArrangement.ts` holds the rules, as pure functions over the derived tiles:

- With no order recorded, tiles keep the room's order. A tile the order does not name goes last, or beside its participant's other tile when that one is placed, so a share that starts stays with its sharer.
- `stagedTiles: null` means the user has not picked: the stage holds the first three of screen shares and games, then cameras, then everyone else. After the first move, newcomers go to the strip. `[]` is a stage the user emptied, which shows a hint; a pick whose tiles have all left falls back to the default.
- A participant whose picked share ends keeps the spot with their own tile.

Game rooms are tiles like the others (`MosaicTile`) and can be moved; a focused game is not draggable, because a drag on its board plays it.

**Drag and drop** (`hooks/useTileDrag.ts`) is native HTML5 with a private data type, so the composer and the file drop zones ignore a dragged tile. Dropping a tile on another swaps their places; between the stage and the strip, or with the focused tile, they trade sizes too. Dropping on the stage or the strip itself moves the tile there. On a stage layout every tile's context menu offers the same move, the local user's included.

`VoiceGrid` does all this only with `arrangeable`, which the desktop hosts pass. `MobileVoiceFullScreen` does not: it has no layout button, and native drag and drop does not work by touch.

---

## Voice Fullscreen

The fullscreen toggle in `VoiceControlBar` flips the `voiceFullscreen` flag in `uiStore`; an effect in `MainContent.tsx` enters/exits the browser's Fullscreen API on `voiceContainerRef`. A second effect listens to `fullscreenchange` and reflects the actual document fullscreen element back into the store, so pressing Esc or system-level fullscreen-exit keeps state in sync.

**Per-stream fullscreen.** A watched remote screen share can also be taken fullscreen from the stream itself, without going through the control bar. `VoiceGrid`'s `streamFullscreen` prop turns it on; `MainContent` (desktop, the owner of `voiceContainerRef`) sets it, and `MobileVoiceFullScreen` does not, so mobile keeps tap-to-focus only. A tile qualifies when it is a stream tile, not local, in `watchingStreams`, and its screen track is `live`: own streams and not-yet-joined streams (the "Watch Stream" placeholder) get nothing. Both entry points call `toggleStreamFullscreen(tileKey)` (`utils/voiceActions.ts`), which sets `focusedParticipantId` to the tile and `voiceFullscreen` to true, so the browser Fullscreen API path above is unchanged. Called on the tile that is already focused in fullscreen, it leaves fullscreen and keeps the focus.

- **Corner button.** In the grid it sits top-right of the qualifying tile, revealed on hover (always shown on `hover:none` / `any-pointer:coarse`, and on keyboard focus). In focus mode it sits left of the Grid button in the `focused-tile-actions` cluster, which carries the fullscreen fade and `data-voice-chrome` for both buttons, and shows the exit icon while fullscreen. `StreamTile`'s `hasFullscreenAction` moves the status badges left to clear it (`right-10` in the grid, `right-36` in focus mode instead of `right-24`).
- **Double-click.** Detected from the click event's `detail` count, not `dblclick`: the first click on a grid tile focuses it at once as before, the layout re-renders, and the second click (`detail === 2`) lands on the focused view, which toggles fullscreen. The browser's count comes from the OS and survives the re-render. On a qualifying focused tile a single click (`detail === 1`) returns to the grid only after `FOCUSED_STREAM_CLICK_DELAY_MS` (300 ms), cancelled by a second click, so leaving fullscreen by double-click does not flash the grid; the pending return is also dropped on any focus change or unmount. Tiles that do not qualify, the member strip and the Grid button keep the immediate behaviour. A second click following a press of the fullscreen button (the button moves when the layout changes, so it usually lands on the tile) does not toggle back.

**Call chat panel:** `VoiceChatPanel` shows whenever `voiceChatOpen` is true, docked or fullscreen. Two buttons toggle it, the chat button of `VoiceControlBar` and `VoiceChatToggleButton` in the call header (between the transfer indicator and the member list toggle); both drive the same flag. In fullscreen the panel keeps its docked place on the right of the fullscreen element and the video column shrinks beside it. The panel does not fade with the idle chrome: the user opened it. Esc still exits fullscreen while typing in it, because the browser owns that key in fullscreen.

**Member list in fullscreen:** the right column (`RightPanel`: `MemberSidebar`, or `DmRosterPanel`/`ActivityPanel` in DMs) normally sits beside `MainContent` in `AppLayout`, outside the fullscreen element. While the browser is in real fullscreen (`useFullscreenElement()` non-null), `AppLayout` drops its `RightPanel` and the fullscreen call mounts one after the chat panel, so the member list toggle keeps working and follows the same persisted `memberListOpen`. The in-page maximize fallback has no fullscreen element: `AppLayout`'s panel stays on screen beside the call and the call mounts none. Entering or leaving fullscreen remounts the panel (`ActivityPanel` reloads friends on mount; the store dedupes in-flight loads).

**Fullscreen chrome:** the channel header and call controls are positioned over the video instead of reserving rows. Docked, the header (`CallHeader`) is a row above both the call and the chat panel; in fullscreen `MainContent` renders it inside the video column instead, so the floating band spans the video only and never covers the chat panel. On macOS the desktop app keeps it as a row in fullscreen too, under the band the system uses for its menu bar (`useMacFullscreenInset`). Their overlay bands use `pointer-events: none`, and only the actual buttons opt back into hit testing, so transparent chrome never steals tile or Grid-button clicks. The header actions leave the top-right Grid corner clear.

In desktop DM and space calls, focusing a share or visible camera in fullscreen
uses a black, unpadded viewport with `object-contain` and no tile ring or radius.
The member strip starts collapsed on entering fullscreen video focus or picking
another video. Its collapsed toggle floats above the call bar; expanding it gives
the strip a separate row and leaves room for the bar. Grid, strip controls and
video badges follow pointer reveal; the focused buttons also reveal on keyboard
focus and stay visible on coarse pointers. The Watch Stream action is available
even before a remote screen track attaches. Juno focus and docked/mobile grids
retain their original layout.

**Video-only grid:** `hideNonVideoParticipants` is a device-local, opt-in voice
preference shared by both desktops and the mobile call header. It filters the
grid and focused strip without modifying call counts, permissions, audio or
subscription intent. A published share remains watchable before its track
attaches. Enabled cameras are shown unless the viewer stopped watching that
native account's camera. Juno is never filtered out. Focus on an excluded tile
clears, and the empty view offers a way to show all participants again.

Both overlays are revealed by **pointer movement** and hidden again after `POINTER_REVEAL_IDLE_MS` (2.5 s) of stillness, via `hooks/usePointerReveal`. `MainContent` owns that state — it holds `voiceContainerRef`, which is the element the pointer moves over — and passes it to `VoiceControlBar` as `revealed`.

This deliberately is **not** `group-hover/voice`, which is what it was until the idle behaviour was added. Hover is geometric: it asks whether the pointer is inside the box. Fullscreen makes `group/voice` the whole viewport, so hover is true wherever the pointer is, both overlays sat at `opacity-100` permanently, and the header band covered the top of the stream with no way to dismiss it short of moving the pointer out of the window. Idle is a question about time and needs a timer.

An overlay carrying `data-voice-chrome` (the `VOICE_CHROME_ATTR` export) holds the reveal open while the pointer rests on it, so stopping on a button to aim does not pull it away. Because the bands are `pointer-events: none`, this only ever matches through the buttons that opt back in — resting over the transparent part of a band still times out, which is correct. An open screen-share or own-view menu pins the control bar for the same reason, since its popover hangs off it.

The docked (non-fullscreen) layout keeps plain `group-hover/voice` and ignores `revealed`. There hover is the right model: the voice surface is a panel with sidebars beside it, so leaving it is something the pointer can actually do. Devices without hover or with any coarse pointer (including hybrid touch laptops) keep both overlays visible in either layout, and `focus-within` keeps them reachable by keyboard.

**Cross-browser API fallback.** iOS Safari (and iPadOS pre-16.4) does not implement the standard `Element.requestFullscreen()` on generic elements, so the enter-fullscreen effect probes for the API in this order:

1. `el.requestFullscreen()` — standard
2. `el.webkitRequestFullscreen()` — older WebKit (some iPads, older Safari)
3. Silent fall-through — pure iPhone Safari has neither API on a `<div>` (only `HTMLVideoElement.webkitEnterFullscreen()` works, which we cannot use for the multi-tile voice container)

When neither native API is available the effect returns without throwing; the `voiceFullscreen` flag still applies `h-screen` to `voiceContainerRef`, which acts as the in-page maximize fallback (header fades, control bar stays, the chat panel stays if open). The exit path mirrors this with `document.exitFullscreen()` → `document.webkitExitFullscreen()` → no-op. Both paths are wrapped in try/catch so a Promise rejection (e.g. user cancels via Esc mid-transition) does not surface as an unhandled error. The `fullscreenchange` listener is registered for both `fullscreenchange` and `webkitfullscreenchange`. Before this fallback, calling the missing API directly threw `TypeError: requestFullscreen is not a function` on iPhone Safari, which surfaced as a full-screen error overlay when an iPhone user crossed the 768 px desktop breakpoint in landscape mode.

**Overlay portals:** While fullscreen is active the browser's Fullscreen API renders only descendants of `voiceContainerRef`. Every overlay reachable during a call (context menus on `StreamTile`/`VoiceUser`/`VoiceChannel`, tooltips on the control bar, `ConnectionInfoPopover`, `ScreenShareSettingsPopover`, `OwnViewControl`, `ConfirmDialog` invoked from voice context-menu actions, `ScreenShareSetup`, the call chat panel's desktop pickers `InputPopover` (emoji/GIF/sticker), `MentionPopover`, `CommandPopover` and `ReactionPickerPopover`, and the root-mounted dialogs the chat panel opens, `ImagePreview` and `UserProfileModal` ("View full profile" from a profile card)) portals through `usePortalContainer()` so it lands inside the fullscreen element. Adding new overlays that can be opened from inside the call must follow the same contract — see `docs/systems/design-system.md` Surface Material Tiers.

---

## Audio Processing

| Feature | Default | User Control | Notes |
|---------|---------|-------------|-------|
| Echo Cancellation | on | yes | Stays on during screen share (Chrome AEC handles it) |
| Noise Suppression | overridden | — | Managed by RNNoise state |
| Auto Gain Control | on | yes | |
| RNNoise (ML) | on | yes | When enabled: browser NS forced off |

**Audio constraints applied to mic track:**
```typescript
{
  echoCancellation: userSetting,     // stays on during screen share
  noiseSuppression: rnnoiseEnabled ? false : userSetting,
  autoGainControl: userSetting,
}
```

**Screen share audio (when enabled):**
```typescript
{
  restrictOwnAudio: true,    // Own-playback exclusion where supported; Electron 43.4+
  echoCancellation: false,
  noiseSuppression: false,
  autoGainControl: false,
  channelCount: 2             // Stereo
}
```

Capture was already unprocessed stereo. LiveKit infers stereo from
`channelCount: 2` and disables DTX and RED for stereo tracks; the explicit
`forceStereo: true`, `dtx: false`, and `red: false` publication options preserve
that behavior visibly. The functional change is the preset upgrade from
`AudioPresets.music` (48 kbps) to `AudioPresets.musicHighQualityStereo`
(128 kbps), approximately 80 kbps more for a screen share carrying audio.

**Persistence:** `voiceStore` with Zustand localStorage. Keys: `echoCancellation`, `autoGainControl`, `rnnoiseEnabled`, `voiceGateEnabled`, `voiceGateThresholdDb`, `screenShareConfig`.

### Voice gate (voice activation threshold)

Mic graph: `inputSource → [RNNoise → ChannelMerger] → inputGain → voiceGate → inputDestination` (published as a clone of the destination track). `inputGain` also feeds `analyser` and the silent keep-alive path; those taps are before the gate.

The gate is an AudioWorkletNode (`voiceGate.worklet.ts`, processor `veyvox-voice-gate`) wrapping the pure `VoiceGate` class in `voiceGate.ts`. `AudioManager.initContext()` loads it with `addModule` (Vite `?worker&url`, bundled to one self-contained script, same-origin so `script-src 'self'` covers it) and splices it in; until it loads, or if loading fails, `inputGain` feeds the destination directly. The published track never changes, so splicing needs no republish.

| | Value | Notes |
|---|---|---|
| Level | mean square of every sample of every channel, one-pole envelope (τ 10 ms), dBFS | after input volume and RNNoise |
| Open | envelope > threshold, effective within one render quantum (2.7 ms) | |
| Hold | 300 ms after the last crossing | bridges word gaps |
| Fade | 5 ms in, 50 ms out (linear per-sample gain) | no clicks |
| Report | `{ type: 'level', levelDb, active }` every 32 ms on the node's port | max envelope over the interval |

Configuration comes from `resolveVoiceGateConfig({ enabled, thresholdDb, pushToTalk })`, pushed by a `useLiveKit` effect through `AudioManager.setVoiceGate()` (kept and passed as `processorOptions` if the node is not loaded yet):

- **Disabled (default):** `gating: false`, the signal passes untouched; the detector still runs at `SPEAKING_THRESHOLD_DB` (-50 dBFS) for the local speaking ring.
- **Enabled:** `gating: true` at the user threshold (-100…0 dBFS, default -50). Below it the published track carries digital silence.
- **Push-to-talk set up (`pttActive`):** gating off, user threshold kept for the ring. Holding the key is an explicit decision to transmit; PTT itself mutes on release.

Running on the audio thread, the gate keeps its timing when the page is hidden and main-thread timers are throttled. `AudioManager.getVoiceLevel()` returns the last report (null while the worklet is not running) and `onVoiceLevel(cb)` subscribes; a context that leaves `running` resets the level to silence so no stale "active" survives.

**Settings UI:** Settings → Voice → Input Device: a "Voice activation" toggle and `VoiceLevelMeter`, a dBFS meter fed by the gate's reports with the threshold as a draggable range input over it (amber below, green while the detector is open). The meter and the ring read the same measurement that opens the gate.

### Speaking indicator (`SpeakingDetector`)

LiveKit's server-side VAD is not used. `SpeakingDetector` polls every 50 ms and writes `speakingParticipantIds` / `speakingUserIds` (identity prefix before `:`):

- **Local:** the gate's `active` flag (its own 300 ms hold). The ring lights exactly when the gate transmits. Fallback while the worklet is unavailable: the `analyser`, measured like a remote.
- **Remote:** one unconnected `AnalyserNode` per audio track (`fftSize` 2048, ≈43 ms, covering most of each poll), read with `getFloatTimeDomainData`, RMS in dBFS against `SPEAKING_THRESHOLD_DB`, 5-poll (250 ms) hold.

The detector used to read 256 bytes (5 ms of every 50 ms) with `getByteTimeDomainData` against a linear RMS of 0.008. That threshold sat at the 8-bit quantization step (1/128 ≈ -42 dBFS), so any voice quieter than about -42 dBFS never lit the ring, although it was clearly audible to others.

**Diagnostics polling:** `subscribeTrackStats` (`hooks/useTrackStats.ts`) runs
one poller while anything reads it: `VoiceGrid` for all visible/observed stream
tiles, the open connection inspector and a running stats recording share it,
and it stops with the last of them. The poll interval is 2 s (raised from 1 s when
the poller became shared), so the connection inspector refreshes at that rate
and the health debounce below spans roughly six seconds of degradation. Tiles consume the shared snapshot and apply the
three-bad-sample / five-stable-second debounce independently, avoiding a full
PeerConnection scan per tile. Publisher CPU attribution is available on the
publisher from outbound stats; viewers receive the publisher's LiveKit
connection-quality signal but cannot infer a remote encoder's CPU limitation.

`primaryScreenTrack` picks the report that stands for a share, since an H.264
share yields two in no promised order: the largest picture among the layers
carrying data, or the largest of all while none is. Packet loss, codec time and
dropped frames cover the last sample only, so a recovery shows; a counter that
is missing or restarted reads as unknown (`null`).

**Connection inspector** (`ConnectionInfoPopover`): opened from the signal icon
in `VoiceControls` and in the `MobileVoiceFullScreen` header. For the share
being sent it shows the negotiated codec, encoder name, encode time per frame
and acceleration. `codecAcceleration` says *hardware* or *software* from
`powerEfficientEncoder` / `powerEfficientDecoder`, and *unknown* when the
browser reports neither the flag nor a known software library. That flag covers
all layers together, so the library name of the full layer wins over it.

**Stats recording** (`stores/streamDiagnosticsStore.ts`,
`utils/streamDiagnostics.ts`): started and stopped by hand in the inspector, it
keeps running with the panel closed and reads nothing unless started. It ends
with the call or after 1800 samples (one hour). Copy JSON gives, per share sent
or received, a summary and one row per sample: size, FPS, bitrate, codec time,
limitation reason, governor cap, drops, freezes, loss and jitter, plus ping. The
result stays in memory until the next recording or a reload, is never uploaded,
and has no names, ids or addresses. GPU, driver, display rate and game are empty
fields to fill in by hand: a page cannot read them.

**Camera preset:** 1280x720, 2Mbps, 30fps, H.264

### Benchmark procedure

The experimental goal is a 1080p60 share that costs the game under 5% of its
average FPS on hardware with a video encoder. Nothing in this repository proves
it; measure per GPU and codec.

1. Pick a repeatable scene (a built-in benchmark or a fixed route), fix the game
   settings, and close other programs. Leave V-Sync and frame limits off, or the
   limit hides the cost. Note GPU, driver, display rate and codec.
2. Join a call with a second device that watches the share at full size, so that
   the full layer is really encoded and its reception can be checked.
3. Capture the scene without a share, then with it, for the same length:
   `PresentMon.exe --process_name game.exe --timed 60 --terminate_after_timed --output_file base1.csv`,
   then `share1.csv`. Alternate until there are at least three pairs.
4. During the shared runs, start a recording in the connection inspector on both
   devices. Confirm there that the encoder is the expected one in hardware, and
   that the receiver gets 1920x1080 near 60 FPS: a cheap share that arrives
   reduced does not count. `fpsCap` shows whether the governor stepped in.
5. Compare: `node scripts/screen-share-benchmark.mjs --gpu "RTX 3060" --codec h264
   base1.csv share1.csv base2.csv share2.csv base3.csv share3.csv`. It prints
   `100 × (without − with) / without` for each pair, the median and the worst, and
   the same for the average FPS of the slowest 1% of the frames. It accepts the
   `MsBetweenPresents` and `FrameTime` columns, asks for `--process` when a
   capture holds several programs, and refuses fewer than three pairs.
   `--gpu` and `--codec` may be repeated to label the pairs after them.

### Playback resilience
- The shared `AudioContext` asks for 30 ms of output latency instead of the
  browser's 10 ms default. One late quantum otherwise makes every voice crackle
  whenever a game or a screen-share encoder holds the CPU.
- A context the system suspends during a voice session is resumed on a bounded
  schedule, without waiting for a gesture the app may never receive (a
  fullscreen game has the focus). Idle suspension is unaffected.
- `useAudioTrackPlayer` retries a playback graph the browser refuses instead of
  throwing. It runs in an effect, where an exception would unmount the app and
  end the call over one participant's audio.

### Capture lifecycle on leave — `AudioManager.releaseInputStream()`

The published mic track is a *clone* of `AudioManager`'s `MediaStreamAudioDestinationNode` output, so `Room.disconnect()` stops that clone but never the upstream `getUserMedia` capture (`AudioManager.currentStream`) that feeds the Web Audio graph. Without an explicit release, the browser tab and OS keep the microphone flagged in-use after the user leaves the call.

`AudioManager.releaseInputStream()` closes that gap: it disconnects `inputSource`, detaches each capture track's `onended` handler and `.stop()`s it, nulls `currentStream`, resets `currentInputDeviceId` to `'default'`, and bumps `streamGeneration` so the next join re-acquires instead of short-circuiting. The `AudioContext` and master bus are left intact so sound effects keep working.

`useLiveKit` calls it on explicit leave, a terminal `RoomEvent.Disconnected` from the current room (including an unspecified reason), a failed connection, and hook unmount. Leave and unmount release even before a room exists, covering the pre-arm/token-fetch interval. Explicit leave releases **before** awaiting SDK teardown, and late teardown cannot clear a newer connection's state.

Channel switches detach the old room reference before calling `room.disconnect()` and deliberately **keep capture warm** for the immediate rejoin. Old room events are ignored; releasing there would defeat the `joinVoiceChannel` mic pre-arm and risk the iOS gesture-window hang. Temporary reconnecting events do not release capture.

A separate input-release generation invalidates acquisitions queued or in flight before leave. Queued jobs are skipped; a late `getUserMedia` result is stopped immediately rather than attached to the graph. A stale denial is not cached for the next call. The browser permission prompt itself cannot be cancelled. New requests after release remain valid and reuse the existing serialized acquisition chain. The mic synchronization effect checks room identity and cleanup after awaits so an abandoned effect cannot reacquire or republish after leaving.

---

## Audio Device Selection (Microphone & Speakers)

Users pick mic and speaker devices in two surfaces:
1. **User Settings → Voice & Video** (`AudioInputSection.tsx`, `AudioOutputSection.tsx`) — full picker with input volume, live level meter, output volume, and a "Play test sound" button.
2. **Bottom-left UserArea quick popups** (`ChannelSidebar.tsx UserAreaPanel`) — opened by the caret buttons next to mute (input picker) and deafen (output picker). Same picker UX, more compact.

Both surfaces are backed by the shared `useAudioDevices()` hook. The store fields `inputDeviceId` and `outputDeviceId` (both `string`, default `'default'`) are persisted in `voiceStore`.

### `useAudioDevices()` hook (canonical enumeration)
- Mirrors `VideoSection.tsx`'s permission/enumeration/devicechange pattern.
- Mount-time probe: `navigator.permissions.query({ name: 'microphone' })`. **Never auto-fires `getUserMedia`** — that requires an explicit user gesture via the returned `requestPermission()`.
- States: `unknown` → `granted` | `prompt` | `denied`. Lists are populated only in `granted`.
- Refreshes both `inputs` and `outputs` on every `devicechange` event.
- Output devices are gated behind microphone permission (no separate output permission exists in browsers).
- Returns `inputLabels` / `outputLabels` maps with disambiguation suffixes for duplicate names (e.g. `"USB Audio (1)"`, `"USB Audio (2)"`).

### Output routing — `AudioContext.setSinkId`
All audio (remote voice, screen-share audio, sound effects) flows through `AudioManager`'s master bus → `AudioContext.destination`. Output device switching is therefore done via `AudioContext.setSinkId(deviceId)`, NOT via LiveKit's `switchActiveDevice('audiooutput')` (which targets `<audio>` elements that are killed by `AppLayout`'s MutationObserver). Safari < 17 lacks `setSinkId` on AudioContext — `AudioOutputSection` detects this (once a real context exists) and falls back to OS default with an explanatory note.

The shared graph is reused but suspended after 1.5 seconds without a call,
remote track, microphone capture or playback. Idle gestures and input-gain
changes do not create or wake the graph. The near-silent Safari keep-alive
oscillator runs only for voice sessions. Connection attempts own independent
holds so teardown from an older attempt cannot drop a newer call's hold.
Playback that starts during a pending suspend queues a resume immediately,
preserving the user gesture where one is available.
When Safari interrupts an active call, foreground return or the next gesture
can recover the graph. Concurrent recovery attempts share one bounded wait
so an unresponsive browser does not stall the voice-room transition.

**Mobile platforms with no per-element output routing (iOS Safari):** `AudioOutputSection` feature-detects `'setSinkId' in HTMLMediaElement.prototype` at module load (cached). When false, the entire section is hidden — no header, no fallback copy. iOS users adjust audio routing via OS controls (Bluetooth menu, Control Center) and do not expect per-app output selection. Android Chrome ≥ 110 supports `setSinkId` and renders the picker normally. The detection runs before any hooks via an outer wrapper (`AudioOutputSection` → early-return-`null` → `AudioOutputSectionInner`) so the inner component's hook order remains stable.

### Touch-close on device pickers
The Audio Input, Audio Output, and Video device dropdowns (`AudioInputSection.tsx`, `AudioOutputSection.tsx`, `VideoSection.tsx`) all listen for both `mousedown` AND `touchstart` (`{ passive: true }`) when implementing click-outside-to-close. iOS Safari does not synthesize `mousedown` reliably from a single tap; without the `touchstart` listener, mobile users would have to tap twice to dismiss an open popover.

### Input pipeline — republish, never `switchActiveDevice`
Input device changes flow through `AudioManager.setInputDevice(deviceId)` (serialized chain). The `useLiveKit syncMic` effect detects the bumped stream generation and unpublishes/republishes via `getFreshTrack()`. This asymmetry vs. the camera (which uses `room.switchActiveDevice('videoinput', …)`) is intentional and documented under "Architectural asymmetry" below — the published mic track is the output of a Web Audio graph (RNNoise, gain, AEC), not a raw `getUserMedia` track.

### Hot-plug seamlessness
The global `devicechange` handler (`hooks/useAudioDeviceChanges.ts`, mounted by `AppLayout`) does four things on every event:
1. **Prune** persisted IDs that no longer exist (`pruneStaleDevices`). A speaker reset this way during a call is announced: "Speaker disconnected — switched to system default". A lost microphone is announced by the recovery below.
2. **Follow the system default microphone** when `inputDeviceId === 'default'` and the `default` entry of the device list changed (`systemDefaultInput`: its label and `groupId`). Chromium does NOT migrate an existing `getUserMedia` track to the new default. With a live capture, `AudioManager.reacquireDefaultInput()` opens the new device, then swaps it into the graph and stops the old one; the published track is a clone of the graph's output, so nothing is republished. If the new device cannot be opened the old capture stays. In a call without a capture (no microphone was connected), `setInputDevice('default')` opens the one that appeared, unless permission was refused. Plain `setInputDevice('default')` does nothing while the default already is the live input.
3. **Re-apply** `setSinkId('')` when `outputDeviceId === 'default'`, for the analogous reason.
4. **Toast** on a *new* `audioinput` group appearing (debounced 1s, deduped by `groupId` for 30s). Toast is informational ("AirPods Pro detected — choose it in Voice settings to switch") — never auto-switches; auto-switch would be a privacy/UX regression for users who deliberately keep a non-default device selected.

### Mic-track-loss recovery
The published mic track is a *clone* of `AudioManager`'s `MediaStreamAudioDestinationNode` output (see `getFreshTrack()`), and a destination-node track does not end on upstream loss — it just outputs silence. So the published track's `onended` is the wrong signal. Instead, `AudioManager` installs `onended` on every track of the upstream `getUserMedia` stream and exposes a subscription API:

- `AudioManager.onInputTrackEnded(cb)` — subscribers receive a `'unplug' | 'revoke' | 'unknown'` reason hint and probe `getUserMedia` themselves to classify.
- Deliberate replacements (`setInputDevice`, `setRnnoiseEnabled`, `setVoiceProcessing` re-init) detach the per-track listener BEFORE calling `.stop()` and null `currentStream` immediately, so subscribers are never notified for non-loss events. A surviving listener (e.g. attached by a future external caller) bails via the `currentStream !== capturedStream` identity check.

`useLiveKit` subscribes to this signal whenever a room is connected, captures `subscriberRoom = roomRef.current`, and on emission:
1. Bail if the room has been replaced.
2. Probe `getUserMedia({audio:{deviceId}})` to classify:
   - Probe succeeds → `setInputDevice(deviceId)` to re-acquire AND call `republishMicrophone(subscriberRoom, lastMicGenRef)` directly (the syncMic dep array does not include `streamGeneration`, so we cannot rely on it to re-fire).
   - `NotAllowedError` → `"Microphone permission was revoked"` (warning toast).
   - Missing (`isMissingDeviceError`) with non-default device → set store to `'default'` and toast `"Microphone disconnected — switched to system default"`. The store change triggers `syncMic`, which re-acquires + republishes via the shared helper.
   - Missing on default → `"Microphone disconnected"`.
   - Other → `"Microphone could not be restored"`.

A device asked for by exact id is missing with `NotFoundError` when no microphone is left and with `OverconstrainedError` when others are. `isMissingDeviceError` (`utils/mediaErrors.ts`) covers both, here, in the mic pre-arm, in `syncMic` (a join with a saved microphone that is gone falls back to the default) and for the camera.

### A muted microphone is never published

`republishMicrophone` (`utils/micPublish.ts`) is the one function that publishes the microphone, for the normal device-change path and the recovery path. No microphone is audible to the room while `isMicEffectivelyMuted()` (self mute, deafen, space or permission mute, push-to-talk released, listen-only):

- While muted it publishes and unmutes nothing; the next unmute replaces a stale track.
- Mute is read again after every await, and while a publish is in flight the raw track's `enabled` follows it, since the sender can carry audio before the SDK reports the publication.
- Publishes of one room run one after another, so a quick mute and unmute cannot leave two microphones.
- A mute during a reconnect acts on the track itself (`silenceWhileReconnecting`): `setMicrophoneEnabled` would wait for the republish.

### Privacy gate — never auto-fire `getUserMedia`
The `useAudioDevices` hook only calls `getUserMedia` from the explicit `requestPermission()` action. The previous `ChannelSidebar.UserAreaPanel.loadDevices` implementation fired `getUserMedia({audio:true})` on every panel open as long as no `AudioContext` existed — which flashed the mic indicator even when permission had been previously granted in another session. That probe has been removed.

### Resolved-default hint
When `inputDeviceId === 'default'` and a stream is active, `AudioInputSection` shows a `Currently using: <label>` subline by reading `AudioManager.getCurrentInputDeviceId()` and looking up the label in `inputLabels`. This makes the "default → which device?" indirection visible to the user.

---

## Camera Device Selection

Users pick a camera in **User Settings → Voice & Video → Video**. Selection is persisted in `voiceStore.cameraDeviceId` (`string | null`; `null` = "let LiveKit/browser auto-pick on next fresh enable").

### Store field
- `cameraDeviceId: string | null` — persisted via `partialize`. No persist-version bump was needed when it was added: the existing merge `{ ...currentState, ...persistedState }` hydrates absent keys from `initialState` automatically.
- Sister action: `pruneStaleDevices()` — sweeps mic, speaker, and camera persisted IDs, resetting any that aren't present in `enumerateDevices()`. Skips a kind whose enumerated set has no non-empty deviceIds (Firefox/Safari pre-permission obscures IDs and we cannot distinguish stale from obscured). Called from `useAudioDeviceChanges` on mount and on every `devicechange` event. Returns which of the three it reset.

### Camera enable path (canonical)
`utils/voiceActions.handleCameraAction()` is the **sole** camera-toggle path — voice-bar button, mobile button, and keybind all call it. It publishes through `publishCamera()` (`utils/camera.ts`), which applies the instance's camera quality and the source from `resolveCameraSource()`. Actions run one at a time and a tap while the camera opens is ignored; a failure is reported by its cause (`describeCameraProblem`).

### Camera codec
`resolveCameraCodec()`: H.264, except VP8 on Android or where the browser has no H.264 sender. On Android H.264 depends on the phone's hardware encoder accepting every simulcast size, and an Android 10 WebView has none; VP8 is encoded in software and every client decodes it.

### Front and rear camera
Phones and tablets (`usesCameraFacing()`) choose a side, not a device: `voiceStore.cameraFacing` (`user` or `environment`, persisted), and `cameraDeviceId` is ignored. On Android the main lens of that side is preferred, as `facingMode` alone may open the ultra-wide. The rear camera is never mirrored.

`selectCameraFacing()` is the only way to change side. With a live camera it calls `restartCamera()`, which swaps the capture behind the same published track, so viewers keep it. If the new side does not open, it goes back to the previous one; if that fails too, the camera turns off. A phone's camera is tried twice (`withCameraRetry`), the second time after 400 ms at 640×480, because Android releases a lens late and some phones refuse a size they list. A swapped capture fires `TrackEvent.Restarted`: anything holding the `MediaStreamTrack` must attach again.

### Hot-swap mid-call
Desktop only; phones use `selectCameraFacing()` above.

`useLiveKit`'s `syncCamera` effect watches `cameraDeviceId`, `isCameraOn`, `isConnected`. When the published track's actual `getSettings().deviceId` differs from the store target (and target is non-null), it calls `room.switchActiveDevice('videoinput', targetId)` — an in-place source swap, no re-publish. Failure path: try to restore the previous deviceId in store (if its track is still live), else disable the camera entirely; toast `"Could not switch camera"`. The `null` ("Auto") target is intentionally a no-op: no force-switch of an already-live publication.

`isConnected` here is strictly `state === ConnectionState.Connected` (`useLiveKit.ts`). Do **not** broaden it to include `Reconnecting` without revisiting the effect — `switchActiveDevice` against a reconnecting room would fail.

### Track-end detection
On `RoomEvent.LocalTrackPublished` for the camera, the underlying `MediaStreamTrack` gets an `onended` listener. When it fires:
1. If `consumeIntentionalCameraOff()` returns true (user clicked the camera off; flag was set in `handleCameraAction`'s disable branch), bail — no probe, no toast.
2. Else re-probe `getUserMedia({video:{deviceId}})` to distinguish causes: `NotAllowedError` → `"Camera permission was revoked"` (macOS Privacy revoke); missing (`isMissingDeviceError`) → `"Camera disconnected"` (unplug); other → `"Camera unavailable"`.
3. Tear down camera state via the unified path: `markIntentionalCameraOff()` → `setCameraEnabled(false)` → `isCameraOn = false` → `broadcastVoiceStatus()` → toast.

The `_intentionalCameraOff` module-level flag in `voiceActions.ts` is the gate. Producers: `handleCameraAction` disable branch, `syncCamera` rollback, the track-end handler's own teardown. Consumer: the track-end handler.

### Two-mode preview (in `VideoSection.tsx`)
| Mode | Triggered when | Source |
|---|---|---|
| In-call | An LK camera publication exists | Attach the LK `MediaStreamTrack` to the preview `<video>` |
| Pre-call | No room or no publication | Open a `getUserMedia({ video: { deviceId } })` stream for the selected device |

Mode is reactive on `isCameraOn` changes. Pre-call streams stop on tab hide (`visibilitychange`), modal close, panel switch, and component unmount; in-call attaches detach the same way but the LK track keeps running.

**Privacy: dormant-by-default.** The pre-call mode never auto-starts. On section mount, `watchMediaPermission('camera')` (`platform/mediaPermission.ts`: the Android shell, else the Permissions API) reports the permission state without firing the camera. The preview tile is dormant (placeholder + "Click to test camera" overlay) until the user explicitly clicks it, or until the prompt-state CTA button triggers `getUserMedia` (which both grants permission and opens preview in one step). Rationale: macOS holds the camera LED on for ~2s after release, so any incidental `getUserMedia` call (probe, transient mount) flashes the LED — a privacy/UX defect. The only entry points to `getUserMedia` are explicit user gestures: dormant-tile click, prompt CTA, "Try again" in the denied banner, and dropdown change while preview is already running.

### Mobile pre-join preview (in `MobileVoiceJoinSheet.tsx`)
The mobile bottom-sheet voice-join flow exposes the same dormant-by-default camera preview pattern as `VideoSection`'s pre-call mode. When the user taps a voice channel on `MobileSpacesScreen`, the join sheet opens with a 16:9 preview tile. The tile starts dormant ("Tap to preview camera") — never auto-fires `getUserMedia`. Tapping the tile, the prompt-state CTA, or "Try again" after a denial calls `openCameraPreview()`, which opens the chosen side on a phone and the persisted `cameraDeviceId` elsewhere.

Lifecycle is hard-bound to the sheet:
- **Arm:** explicit user tap inside the sheet (any of the entry-point buttons).
- **Disarm:** sheet close (any path: backdrop tap, close button, channel switch, Join Voice tap which transitions to the in-call flow). The single source of truth for "camera off when sheet closes" is the cleanup effect on the component's unmount — the parent (`MobileSpacesScreen`) removes the sheet, the cleanup runs `stopPreview()`, and tracks are stopped + `srcObject` cleared.
- **Tab-hide:** matches `VideoSection` — release on `visibilitychange === 'hidden'`, no auto-resume; user must re-tap.
- **Camera switch:** while the preview is live and more than one camera exists, a button on the tile moves to the next one (`useCameraSwitch`, the same hook as the in-call pill). The choice is kept and carries into the call.

The `<video>` element is set up identically to `VideoSection` for iOS Safari compatibility: `autoPlay playsInline muted` attributes on the element, `srcObject` set after the `await getUserMedia`, and a defensive `videoEl.play().catch(() => {})`. iOS Safari requires `autoPlay` because the user-gesture context expires across the await — `play()` alone fails silently.

### Architectural asymmetry: mic republishes, camera switches
Mic publishes the output of a Web Audio graph (RNNoise, gain, AEC) — `LocalParticipant.switchActiveDevice` cannot operate on it because the published track is a `MediaStreamAudioDestinationNode.stream`'s track, not a raw mic track. Mic device changes therefore unpublish/republish via `AudioManager.getFreshTrack()`. Camera publishes the raw `getUserMedia` track and uses `switchActiveDevice` for in-place swaps. **Do not unify.**

### Room-local device switching
`switchActiveDevice` stays inside the connected LiveKit room. It neither changes the selected server/account nor creates another signaling or credential path.
