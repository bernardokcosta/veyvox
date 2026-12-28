# Voice, Video & Calls System

The media connection reports its state changes through
[central diagnostics](diagnostics.md), without people, rooms, device names or
addresses. Reporting is best-effort and changes nothing about a call.

Source files:
- Server: `crates/services/src/voice/` (seats, permissions, DM calls), `crates/media/` (the media program), `crates/protocol/src/{voice,media}.rs` (messages)
- The call, without React: `packages/web/src/voice/`, see "The call in the client"
- Around it: `hooks/useCall.ts` (microphone, camera and share follow the settings), `hooks/useCallVideo.ts` (draws a picture), `stores/voiceStore.ts`, `utils/voice.ts`, `utils/voiceActions.ts`, `utils/camera.ts`, `utils/screenShare.ts`
- Shared: `packages/shared/src/media.ts` (messages about media), `packages/shared/src/constants.ts` (bitrate matrix, resolutions)
- Sound: `audio/AudioManager.ts`, `audio/SpeakingDetector.ts`, `audio/voiceGate.ts` + `audio/voiceGate.worklet.ts`

---

## The call in the client

Everything about a call goes over the one WebSocket; sound and pictures go over
two WebRTC connections to the media program (`veyvox-media`, mediasoup), one for
sending and one for receiving. There is no token and no second signalling
connection. The events are in [websocket.md](websocket.md#calls), and what goes inside of
`voice_media` is in `crates/protocol/src/media.rs`.

| Module of `src/voice/` | Does |
|---|---|
| `callMedia.ts` | `CallMedia`: the two connections, what is sent, what is watched, repairs, statistics. Knows no store and no React |
| `mediaSignal.ts` | requests over the socket and their answers |
| `callSession.ts` | joining, leaving, staying in a call; writes the outcome to the stores |
| `encodings.ts` | how the microphone, a share's sound and a camera are encoded |
| `watchList.ts`, `drawnPictures.ts` | which pictures are asked for, and how large, from how large they are drawn |
| `participants.ts` | the people of a call, and whether each share is still the same one |
| `shareWatchers.ts` | who watches the own share |
| `connectionQuality.ts` | the rating behind the signal bars |
| `prepareCalls.ts` | lets the browser look at the graphics card after signing in, so that joining does not wait for it |

`CallMedia` keeps **what should be** (outgoing tracks, watched pictures) apart from
**what is**. Every `ready` of the server builds new connections and sets up again
everything that should be; the rest of the client does not take part in it.

### What is sent

| | Encoded as | |
|---|---|---|
| Microphone | Opus mono, at the channel's quality (48 kbit/s in a DM call), high priority | FEC and NACK on, DTX off: silence is sent like speech, since leaving it out clips the first syllable after a pause |
| Sound of a share | Opus stereo, 128 kbit/s | likewise |
| Camera | VP8 in up to three sizes (full, half, quarter) | every browser encodes several sizes of it, whatever its video chip accepts |
| Screen | see "Screen Sharing" | |

- **Only what somebody looks at.** The server says for each picture the largest size
  anybody wants (`wanted`). Larger sizes, or all of them, stop being encoded after
  3 s, and start again at once.
- **The same track goes on.** Another device, another camera, a changed quality or a
  changed size never makes a new connection or a new track: `replaceTrack` and
  `setParameters` do it. Only another codec, or a camera or share that gets another
  number of sizes, is sent anew, over the same connection.
- **Mute** switches the track off here at once, without the server. After 2 s the
  sender stops, so a muted microphone costs nothing; until then it sends silence and
  talking again starts without a delay.

### What is received

Voices come by themselves. A camera or a share is asked for with the size it is drawn
at (`watch`), starts paused, and flows once this client can play it (`drawing`).
See "Video From Others".

The server measures what each connection carries and picks the size that fits, a shared
screen before cameras. It never goes below 400 kbit/s, so a voice and the smallest
picture always go on. **The clock of the server has to run at the right speed**: a
virtual machine whose clock is slow makes the network look as if it filled up, and
pictures stay small.

### Staying in a call

| What happens | What the client does |
|---|---|
| The WebSocket is away and its session goes on (`resumed`) | nothing; sound and pictures never stopped |
| The WebSocket comes back with a new `ready` | asks for its seat again (`voice_join`, or `dm_call_accept` in a DM call), then `voice_status`. The server answers with a `ready` for the media |
| A media connection breaks, or the network changes | ICE restart: the connection, its tracks and decoders stay. Up to four attempts, 1 s after a mere gap, at once after a failure |
| It cannot be repaired | asks the server for a fresh start, at once and then after 2, 5, 10 and 30 s |
| The worker of the call ended | a new `ready` without anything before it, if another worker takes the call: connects again and goes on sending and watching what it did, muted if it was |
| No worker runs, or the media program is away (`unavailable`) | shows "Reconnecting"; a `ready` follows when one runs again. The seat stays |
| Another device of the account takes the call | `voice_disconnected { displaced }`: this one leaves it, with a notice, and does not come back by itself |
| No socket for 3 minutes (a computer that slept) | ends the call but keeps the channel selected, with Retry. A microphone must not open hours later |

After a new `ready` the roster says who sits where. If this account sits in another
call, or still sits in this one although its own seat must be gone by now (60 s), another
device has it, and it keeps it.

---

## Workers

`veyvox-media` runs as several processes ([why](../decisions/0005-media-worker-processes.md)). The one the
server starts is the **supervisor**. It starts itself again as `veyvox-media worker`, once for each port,
and talks to these workers the way the server talks to it. A worker carries calls with mediasoup; a call is
with one worker.

| File of `crates/media/src/` | Does |
|---|---|
| `supervisor.rs` | reads the orders of the server, keeps the workers running |
| `calls.rs` | which worker carries which call, and what happens when one ends. State alone, no I/O |
| `worker.rs`, `engine.rs` | the process of a worker; mediasoup and its port |
| `call.rs` | one call |

**A worker has a position**, which gives it its port: `MEDIA_PORT` plus the position. What is at a position
is gone, starting, or available. It is available once its port is open, and only then gets calls. A new call
goes to the available worker with the fewest people.

**When a worker ends**, because it failed or because it is stuck:

1. Its calls move at once to other workers, everybody in them. The supervisor knows who is in a call and what
   they may do, so the server is not asked. Everybody affected gets a new `ready` and connects again.
2. Without an available worker they get `unavailable`, and `ready` once there is one. Whoever leaves
   meanwhile is not brought back.
3. The position gets a new worker after half a second. If that one ends within a minute, the waits are 1, 2, 4,
   8, 16 and then 30 seconds, each up to 10 % shorter or longer.
4. Calls stay where they are when it is back. Moving them would interrupt them again.

Other calls are not touched: their connections and the ports they use belong to another process.

- **One end is handled once.** News of a position come one after another over one channel that waits instead of
  dropping any: started, what it said, ended. What an old worker said about a call that moved is not handed on.
- **A stuck worker is ended.** It asks its media thread every 5 seconds whether it is there, and ends itself
  without an answer in 10. The supervisor ends one that takes no orders for 5 seconds, and so does the server
  with the supervisor. A call that failed inside a worker ends that worker with the next order for it.
- **A call that lost two workers within a minute waits for the one it was with last**, for up to a minute. What
  somebody in it sends may be what ends them, and must not end one after the other.
- **Requests from before are refused.** A place takes nothing but `listen` until it got one, so a `connect`
  that was on its way when the worker ended does not break the new connection.
- **The supervisor carries no packets.** If it ends anyway, its workers end with it and the server starts it
  again, as before.

How the workers do is in the [metrics](deployment.md#8-metrics). `crates/media/tests/recovery.rs` kills real
workers from outside; the program has no switch for it. To try it with a call of your own, send one worker the
signal `ABRT`, which is how mediasoup ends itself:

```bash
MEDIA_WORKERS=2 pnpm dev:server
kill -ABRT "$(pgrep -f 'veyvox-media worker' | head -1)"
```

How long calls are quiet then, and what a call costs and sounds like on a bad network, is measured with real
browsers: `node benchmarks/bench.mjs recovery` and `calls`, see [benchmarks](../../benchmarks/README.md#calls).
The same file says how to measure what a share costs a game.

---

## Voice Channel Join Flow

The sidebar's status row places the RNNoise toggle immediately before Disconnect.
Its microphone-with-sparkle icon is always intact (never crossed out), mint when
active, with `aria-pressed` and localized help explaining that it does not mute.
It changes only the existing `rnnoiseEnabled` preference, not microphone mute or
other processing options. The bottom row holds camera, screen share, soundboard
and Games.

Space voice channels also support a shared [soundboard](soundboard.md). The server
authorizes playback and signals only participants' voice-owning sockets; clients
play through the existing master output bus, independently of microphone capture.

They also run plugin games: the Games buttons in the voice sidebar and in the
desktop/mobile call controls open the channel's games, and a room shows as a tile
of the voice mosaic. A game reuses voice membership and changes no capture, mute,
RNNoise or media state. See [games-platform.md](games-platform.md).

1. Client sends `voice_join { channelId }`, then `voice_status`. If the socket is away it waits for it
2. Server checks CONNECT and seats the user; one seat per person. A seat elsewhere, or on another device, is given up
3. Server works out what is imposed on the user: space mute and deafen, and no permission to speak
4. Server sends `voice_media { event: 'ready' }` with what the client needs to connect; the client answers with `listen` and is connected
5. The microphone is sent as soon as it is open. A join that has no `ready` after 15 s fails with `connect_failed`
6. Server broadcasts `voice_state_update { action: 'join', channelElapsedSeconds }` to whoever sees the channel. `channelElapsedSeconds` is the whole occupied duration computed by the server, so client/server clock skew cannot change the channel timer; the client advances it from receipt time on one shared, visibility-aware one-second beat. The duration survives participant joins and reconnect grace, and resets when the last participant leaves.

Selecting a voice channel also clears any local outgoing DM ring immediately.
`voice_join` replaces the old call on the server, and a delayed end echo cannot
disconnect the new space session.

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
refresh. While somebody is in a call of the space, the server sends `space_voice_state`
to each member whenever members, roles or overrides change (`voice_access_changed` in
`crates/services/src/voice/mod.rs`). It holds the calls that this member can see, from
the same function that fills `ready`. It comes over the same connection as the other voice
events, so it cannot be older than one of them. The client applies it via
`utils/voiceStateSync.applySpaceVoiceState`.

### Microphone pre-arm (iOS user-gesture discipline)

`utils/voice.preArmMicrophone` (called by `joinVoiceChannel`, `startDmCall`, `joinDmCall` and `acceptIncomingDmCall`) fires `AudioContext.resume()` and `AudioManager.setInputDevice(inputDeviceId)` (which ends in `getUserMedia({audio:…})`) **synchronously inside** the click handler, before the `connectFn(channelId)` call. iOS Safari only surfaces the microphone permission prompt when `getUserMedia` is invoked from inside an active user-gesture; `useCall` opens it only once there is a call, many awaits past the gesture window. iOS PWA standalone is especially strict and would silently never surface the prompt; the user would see "Waiting for others to join…" indefinitely until they locked/unlocked the device (which iOS treats as a fresh activation).

Pre-arm is fire-and-forget: the microphone opens while the server gives the seat, and `AudioManager.inputSwitchChain`'s serialization guarantees that the later call in `useCall` finds the open capture (no double prompt, no second `getUserMedia`).

### Listener mode (`micPermissionDenied`)

When the user denies the prompt (or has previously denied at the OS level), the pre-arm's `setInputDevice` rejects with `NotAllowedError`. The `voiceStore.micPermissionDenied` flag is set to `true` and the join proceeds anyway: the user is in the call and hears others, and sends no microphone. `useCall` does not open one while the flag is set.

The flag clears via:
- `requestMicPermission()` (in `utils/voice.ts`) — must be called from a user-gesture handler (button click). Clears `AudioManager.inputDenialError` cache, calls `setInputDevice` from a fresh activation. On success, sets `micPermissionDenied=false`, and `useCall` sends the microphone.
- `voiceStore.leaveVoice()` / `handleForceDisconnect()` / `resetSession()` / `reset()` — flag resets so the next join attempts a fresh prompt.

UI affordances:
- **Mobile (`MobileVoiceFullScreen`):** banner below the header reads "Microphone access denied — You're listening only". A right-aligned "Allow microphone" button calls `requestMicPermission()`.
- **Desktop (`VoiceControlBar`):** *(Future)* — same listener-mode state needs a parity affordance. Desktop is unaffected by the iOS gesture-window bug in practice (browsers there prompt on `getUserMedia` regardless of activation state), but if a desktop user denies the prompt, the same flow applies.

`AudioManager.inputDenialError` caches the most recent `NotAllowedError`. Subsequent `setInputDevice` calls re-throw the cached error rather than firing a second `getUserMedia` — iOS otherwise would queue a second prompt that has lost its activation, leading to a silent hang. Cleared by `AudioManager.clearInputDenial()` (called from `joinVoiceChannel`'s pre-arm and from `requestMicPermission`).

**What somebody may send.** SPEAK allows the microphone and the camera, STREAM a share
and its sound; in a DM call everything is allowed. The server decides it for every
`publish`, and takes a track away when the permission goes (`track_removed` for the
own track: the client turns the camera or the share off).

**One seat per account.** Media events and `voice_status` count only for the session that
holds the seat. A second tab or device that joins takes it over, and the first gets
`voice_disconnected { reason: 'displaced' }`.

**Coming back.** Closing the seat's WebSocket starts a 60-second grace period instead of
removing the person, and their media goes on meanwhile. Explicit leave, moderator
disconnect, displacement and refused joins end the seat at once.

A short reconnect is not a leave for the sounds: `SoundController` counts the user in the
room while `voiceConnectionStatus` is `reconnecting` (`isInVoiceRoom`), so neither the
disconnect nor the join cue plays, and it keeps its participant and watcher baselines.
`callSession` sets `isCallConnected` and the status in one update. A reconnect that gives
up plays the disconnect cue.

**A failed return keeps the call.** `connect(id, isDm, { keepIntent: true })` is what
Retry (`VoiceControls`, `MobileVoiceMiniBar`) and re-selecting the kept channel use. When
it fails the channel or DM call stays selected with `network_disconnect`, so Retry stays
too. It leaves with `connect_failed`, as a failed first join does, when the server refuses
the seat. `joinVoiceChannel` treats re-selecting the current channel as a reconnect
whenever `voiceConnectionStatus` is `disconnected`, and as a no-op otherwise.

---

## DM Call State Machine

States: `ringing` → `active` → destroyed

A call's rules depend on its conversation. A ringing 1-on-1 call ends when either
side ends or declines it. Once it is active, hanging up takes only the sender out:
the member left alone waits five minutes for a rejoin before the call ends. A group
call is shared: members come and go, and it ends only when nobody is left in it.
The call records which kind it is when it starts (`Call::is_group` in
`crates/services/src/voice/rooms.rs`). The rules are in `voice/calls.rs`.

| Event | 1-on-1 | Group | State |
|-------|--------|-------|-------|
| `dm_call_start` | Room created, caller bound, 60s timeout starts | same | ringing |
| `dm_call_incoming` | Broadcast to DM members (excludes caller) | same | ringing |
| `dm_call_accept` | First accept: ringing→active, caller and acceptor seated | same; later accepts join the running call (late join) | active |
| `dm_call_reject` | Room destroyed, `dm_call_rejected` to all members | The call remembers who declined, `dm_call_rejected` to the decliner only. If the call still rings and every member but the caller has declined, it ends as in a 1-on-1. Ignored from the caller or a participant | destroyed, or unchanged |
| `dm_call_end` | From the caller while it rings: room destroyed, `dm_call_ended` to all members. Active: as in a group, then the waiting period below | From the caller of a call nobody joined: ends it. From a participant: that participant leaves (`voice_state_update` leave), and the call ends when it was the last one. From anyone else, in both kinds: the same as `dm_call_reject` | destroyed, or unchanged |
| Timeout (60s) | Still ringing: room destroyed, `dm_call_ended` | same (nobody but the caller joined) | destroyed |
| One member left for 5 min | Room destroyed, `dm_call_ended` | does not apply | destroyed |

**Waiting for a rejoin** (`update_waiting`). When an active 1-on-1 drops to one
member, the DM members get `dm_call_waiting { dmChannelId, endsAt }`, and a second
one with `endsAt: null` when somebody rejoins. `ready` carries the running deadline
as `waitingUntil`; the client keeps it in `voiceStore.dmWaitingUntil`. The call ends
at once when both are out.

Every call ends in `close_call`: it takes the seats away, sends a `voice_state_update` leave
for each participant still seated, then the end event, and stores how the call ended in its
message. A ringing call its caller leaves behind by starting another call or joining a voice
channel ends the same way, through `stop_ringing_of`. Every other leave goes through
`vacate` (`voice/mod.rs`), whatever its cause: hanging up, another room, a connection that
did not come back, or a deleted account. It tells whoever sees the call, and ends a DM call
that it leaves empty.

**Starting a call in a DM that has one.** `dm_call_start` in a DM with a call
joins that call for a member who is not in it (the same path as
`dm_call_accept`), so two members pressing call at once end up in one call. A
member already in it (a participant, or the caller of a call still ringing,
from another tab) gets `error { code: 'dm_call_in_progress', dmChannelId }` on
the sending socket only. The client clears its calling state on refusal.

**Client.** The DM header call button (desktop `MainContent`, mobile
`MobileChatScreen`) becomes a join button when the server reports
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
`not_dm_member`, or `dm_call_in_progress` for the caller while it still rings, with the
call id the client sent in `dmChannelId`. A client that joined that call on its side (`joinDmCall`, the
incoming modal) leaves it again on `dm_call_not_found` or `not_dm_member`.

**Edge cases:**
- Starting a new call or joining a voice channel ends any other call the same caller still rings (`stop_ringing_of`)
- The caller's connection breaks while it rings → the call ends when the session cannot come back any more (60 s)
- A ring nobody answers is never declined by the client. The incoming card stays for the server's 60 seconds and then clears locally, so the history says `missed` and the account's other devices keep ringing until then
- Participants drop to 0 in active state → room destroyed, also after the last participant's grace expiry, room change or account deletion
- `ready` does not report a ringing group call to a member who declined it, so a reload within the ring does not ring them again

---

## DM Calls in the Client

Call signaling uses the current socket and `dmChannelId`. One-on-one and group calls
have one room on the server, whose id is the DM's own.

Each incoming/active/outgoing slot carries the DM ID. `sendDmCallEnd` and
`handleDisconnectAction` are the common hang-up path.

**Accepting (`acceptIncomingDmCall`):** Sets `activeDmCall` from the ring and clears `incomingCall` directly in the click handler. It does not wait for the server's `dm_call_accepted` response (races with `connectFn`'s async AudioContext resume). Starting, joining and accepting a call arm the microphone inside the tap (`preArmMicrophone`, see "Microphone pre-arm"). The desktop video button starts or joins the same call and turns the camera on once it is connected (`turnCameraOnInDmCall`).

**`dm_call_accepted` enters the call only for the caller** (the session with `outgoingCall`, when the event names that call). An acceptor entered it in the click. Being connected to a call says nothing: a session sitting in a voice channel while the call was answered on another device stays out.

**Who answered.** `dm_call_accepted.answeredByUserId` is the authenticated native account ID. Clients stop their ring only when the event identifies their ringing DM and their account answered. Another member's group acceptance does not stop this user's ring, while acceptance in the user's other session does. Incoming payloads cannot supply the acceptance actor.

**One native call at a time.** The current server's voice/call handlers leave the previous room when joining another. Client state clears the mutually exclusive space/DM slot; a stale socket/session cannot tear down a newer connection.

**Passive ready handler:** After a page refresh the ready payload names the active calls, and the client does not enter one by itself. The user accepts again. Otherwise two sessions of one account would take the seat from each other.

**A DM call has no `currentVoiceChannelId` (space↔DM are mutually exclusive).** Entering a space channel clears `activeDmCall` (`setCurrentVoiceChannel`); entering a DM call must clear `currentVoiceChannelId`. The latter is done by `clearSpaceVoiceForDmCall()` (`utils/voice.ts`), invoked synchronously at the top of `connectCall()` when `isDm`. Without it, `VoiceChannel` renders the occupant list for `currentVoiceChannelId` from the **live participants**, so a lingering space `currentVoiceChannelId` maps the DM call's participants onto the old space channel — the caller/acceptor appears to still be sitting in it. The server already drops the user from the space room, so this is a client-state fix; it also optimistically removes self from the old channel's `voiceUsers` for an immediate sidebar update. Regression test: `utils/clearSpaceVoiceForDmCall.test.ts`.

**Caller connect guard.** In `dm_call_accepted`, the caller connects to the DM room when the store's `outgoingCall` names that DM and no `activeDmCall` is set (only the initiating session ever sets `outgoingCall`) — **not** on `!isCallConnected`. A caller sitting in a space voice channel is connected; gating on that would skip the DM call and strand them in the space channel. `connectCall()` does nothing for the call it is already in, so that condition is sufficient.

**DM-call teardown is scoped to the named native DM (`teardownDmCall`).** An
end/rejection clears its own slots and leaves the media only when that DM is
active and no space voice channel has taken over. Canceling an unanswered call
locally or losing it to a rejection, timeout, correlated refusal or ready
snapshot also invalidates its pre-armed microphone request and stops an open
capture, unless an active or connecting voice room already owns it. That
ownership includes an audio hold acquired before the context resumes
and the store reports `connecting`. Acceptance and switching to a space
channel hand off capture instead of releasing it.
After ending or declining a DM call, that same conversation's Start/Join/Accept
controls wait for the current socket to acknowledge processing the command
before letting a new attempt arm its microphone. Other conversations are
unaffected; see [WebSocket ordering](websocket.md).

### Native SoundController Identity

Sound self-checks use the authenticated native account ID, including during
teardown. The local user's own join/leave must not play another participant's cue.

**Ending a call** empties `participants` and the connection state in one update, so the
others do not seem to leave one by one before the disconnect cue.

**Sound effects.** The full system-sound inventory and trigger map lives in
`docs/systems/sounds.md`.

**Games.** The messages of a real-time game do not use the media of the call. `GameChannel`
(`packages/web/src/games/channel/`) has a connection of its own to `veyvox-play`, in a worker
([games-platform.md](games-platform.md#real-time)). The call only decides who may have it: somebody
who sits in the call and has the room open. Leaving the call closes it.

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
- The server also keeps them in memory with the other facts of the space, and applies them to every seat
- Broadcasts `voice_space_muted` / `voice_space_deafened` to whoever sees the channel
- **A bot seat is moderated per channel.** A bot sits in several channels at once, so a mute or deafen sent with `channelId` of one of its seats is stored per channel in `bot_seat_restrictions` (`channel_id`, `bot_id`, `restriction_type`), not in `voice_restrictions`. It is announced with `botSeat: true`, re-announced when the bot takes that seat again, listed in `space_voice_state` / `ready` as `spaceVoiceStates["spaceId:botId:channelId"]`, and shown like a person's moderator mute, in that channel only (`isVoiceFlagIn`, `utils/permissionMute.ts`). The rows go when the bot leaves the space or the channel is deleted. `voice_disconnect` with `channelId` takes the bot out of that seat only; bots are not moved. As for a person, the server enforces it.

### 3. Permission Mute (automatic, ephemeral)
- Triggered when user loses SPEAK permission (role update)
- `voice_access_changed` works it out again for everybody in the calls of the space. Who may not be in a call at all any more leaves it
- NOT persisted — derived from role permissions on demand
- Broadcasts `voice_permission_muted`
- **A bot seat (`bot_voice_join`) is judged per channel.** A bot sits in several channels of a space at once and SPEAK is computed per channel, so its flag is kept per seat, not per space. The event then carries `channelId`; `space_voice_state` / `ready` list it as `spaceVoiceStates["spaceId:botId:channelId"]`. A bot muted in one channel is not muted in its others; leaving the muted seat sends `muted: false` for that channel. The web client checks both keys through `isPermissionMutedIn` (`utils/permissionMute.ts`). A moderator's mute and deafen of a bot seat: section 2.

**Effective state:** `effectiveMuted = isMuted || spaceMuted || permissionMuted`, and always true in the AFK channel

### 4. Listener-local mute and volume ("Mute User", the volume slider)
- Local to the listener, never sent to the server. `voiceStore.participantMutes` / `participantVolumes`, persisted.
- A person is keyed by user id: muted once, muted wherever you meet them.
- A bot can sit in several channels at once and each seat plays its own audio, so a bot is keyed per seat, `userId@channelId` (`utils/voiceLocalKeys.ts`, `voiceSeatKey`). Muting or turning down a bot in one channel leaves its other seats alone. Reads accept both keys, so a mute stored under the plain id before this existed still holds; unmuting a bot lifts both. Bot detection reads the open space's roster, then the voice participant's cached user.

### Move & Disconnect
- `voice_move`: Requires MOVE_MEMBERS and role hierarchy. Same space only; the target must be able to see and connect to the destination. The roster changes in one update, and the media connections start anew in the new channel. Camera, screen share and the open game are off there.
- `voice_disconnect`: Requires DISCONNECT_MEMBERS. Full teardown.
- Space mute/deafen, move and disconnect of another member also require outranking them in the role hierarchy (permissions.md, "Rank"); a refusal is a WS `error` with `code: 'role_hierarchy'`.

### AFK moves

- The configured AFK voice channel denies `SPEAK` to everyone, including the space owner and all administrators. Channel settings show the permission locked off. Joining does not pre-arm the microphone, and the server takes none. Saving the designation applies at once to whoever is in the channel. Clearing a restriction preserves the user's mute preference.
- Config lives on the space (`afkChannelId`, `afkTimeoutSeconds`; api.md, "Spaces"), set by MANAGE_SPACE; the client enforces it on itself (`hooks/useAfkVoiceMove.ts`, pure rules in `utils/afkMove.ts`).
- The server does not listen to voices, so each connected client watches itself: while live in a space voice channel, silence longer than the timeout moves it to the configured channel through the ordinary join flow. Speaking, (un)muting, (un)deafening and joining all count as activity; the check runs every 10 s.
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
  codec: 'auto' | 'vp9' | 'h264' // Device-local preference, not the negotiated result
}
```

### Build Pipeline (`buildScreenShareOptions()`)
1. New profiles default to the Automatic 1080p60 target with an automatic bitrate. The codec is the one `resolveScreenShareCodec` finds for this device (below); the stored choice is never rewritten.
2. Resolve bitrate (permitted custom > host override > codec recommendation), scaling the recommendation or override to actual dimensions in native mode. H.264 has conservative higher recommendations than the VP9 matrix, such as 10 vs 8 Mb/s at 1080p60. They are ceilings, not received-quality guarantees.
3. Clamp to instance limits (minBitrateKbps, maxBitrateKbps).
4. Content hint: `'detail'` (text) or `'motion'` (gaming)
5. Degradation preference: preserve resolution for text, balanced for gaming

### Lighter layer (`utils/screenShareFallbackLayer.ts`)
A single picture leaves the server nothing smaller for a viewer whose downlink cannot
carry it, so the full stream congests the link that also carries voice. H.264 and VP8
shares are therefore sent in two sizes: the full picture and a copy at half size, at most
540 on the short side, at most 30 fps and at most the smaller of 1.5 Mb/s and a quarter of
the full bitrate. The server moves only the constrained viewer down and back. The size
comes from the captured track, not the request; sources under 540 on the short side keep
one size.

- Not used for VP9, Android's MediaProjection path, Firefox or Safari. A VP9 share has one
  picture size and adapts less per viewer.
- A size nobody watches is not encoded.
- Quality changes derive the copy anew. Only when the number of sizes changes is the share
  sent again, from the same capture.
- Viewers ask for twice the painted size of a share, so only thumbnails settle for the copy
  by choice.

### Frame rate governor (`utils/screenShareGovernor.ts`)
While a share is live its sender stats are read every 4 s. Three consecutive
reads with `qualityLimitationReason: 'cpu'` lower the live frame rate to 30,
then 20; 60 s without it raises one step, and that wait doubles (up to 15 min)
when a raise fails. Sizes that are not sent do not count. `voiceStore.screenShareFpsCap` carries the ceiling, applies
to capture and senders through the normal live-update path, keeps the chosen
bitrate, is never persisted and never rewrites `screenShareConfig`.

### A share beside a game
A share takes all the upload there is, and every packet of a game then waits in the router
behind it. So `GameChannel` calls `holdShareBack()` when a real-time game connects, and ends it
when the game closes. In between it
(`utils/shareUplink.ts`) reads the sender statistics once a second:

- Three reads in a row in which the sent video fills 85 % of the estimated upload limit the share
  to 60 % of that estimate, at least 300 kbit/s. If it still fills the upload, the limit goes
  down again, to 80 % of itself or less.
- While there is room, the limit goes up by half. After a raise that was too much it waits longer
  before the next one, up to 128 reads.
- The limit is never saved and does not change the chosen quality. It is gone when the game closes.
- A share that does not fill the upload is left alone.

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
the end of the call all retire the native session; a change of codec or
successful reconnect keeps it.

Native ownership is registered before publication negotiation, not only after
success. The end of a call can retire a pending share; after each await, track
liveness, the call and ownership are checked before adopting the share.
Cancellation takes back what was sent and never revives an ended
track. Setup generation checks keep a late result from erasing a reopened
preview, and unmount disarms in-flight source selection as well as its capture.

Desktop compatibility revocation unmounts the ordinary app, closing setup and
clearing local call/voice intent. `useCall` leaves the call as it unmounts, which closes
both connections and releases microphone, camera and native capture. WS traffic also
stops while blocked.

The native bridge, controlled-window proof and remaining HDR/ARM64/package
acceptance gates are documented in [desktop.md](desktop.md) and
[desktop-security.md](desktop-security.md).

### Codec and sender parameters
`resolveScreenShareCodec()` (`utils/screenShareCodec.ts`):

| Where | Automatic | A manual VP9 or H.264 |
|---|---|---|
| Chromium, Electron, Safari | H.264: video chips encode it, which leaves the processor to the game being shared | as chosen |
| Firefox | VP8: it encodes H.264 only in software and in a low profile | as chosen |
| Android app | VP8: its WebView has no H.264 of its own, and the phone's may refuse the odd sizes of a phone screen | VP8 |
| Browser that cannot send the wanted codec | VP8 | VP8 |

- H.265 was a choice once. Few viewers can play it, and the server passes a share on as it
  is, so a saved `h265` reads as Automatic.
- Of the H.264 profiles this browser and the server share, High is preferred.
- Selecting H.264 does not guarantee hardware encoding. The codec and
  `encoderImplementation` reported by WebRTC are shown in the connection inspector. If
  Chromium reports the OpenH264 software fallback for the full size, the publisher also
  receives a localized warning. The read retries briefly while the encoder does not say.
- Quality changes go through `setParameters` on the running sender. Only another codec (or
  number of sizes) sends the share anew, from the same capture and without a prompt. For
  the viewers it is away for a moment and stays the same share.
- Pictures are sent at `low` priority and the microphone at `high`, so video yields to
  speech when there is not room for both.
- A share starts at 1 Mb/s (`videoGoogleStartBitrate`), so that text is readable at once.

### Instance-Level Limits (admin-configured)
- `allowedResolutions`, `allowedFramerates` (CSV in instance_settings)
- `maxResolution`, `maxFramerate`, `maxBitrateKbps`, `minBitrateKbps`
- `allowCustomBitrate` toggle
- `bitrateMatrixOverrides` (JSON sparse overrides)

**Whose limits apply.** The selected native server's `settingsStore.streamingLimits` governs the call. The primary API refreshes this one document; quality controls, labels, `buildScreenShareOptions` and `useCall` read it. A late refresh applies to the encoder without rewriting saved preferences.

**Effective config, never written back.** `effectiveScreenShareConfig(config, limits)` (`utils/screenShare.ts`, pure) fits the saved config to the host's limits at use time: nearest allowed height (a disallowed `'native'` becomes the highest allowed height, and only-native allowed gives `'native'`), nearest allowed frame rate, and the custom bitrate dropped where not allowed or clamped to the range. An empty allowlist leaves its value alone. `buildScreenShareOptions`, the highlighted pills and the stream tile label all use it. Nothing writes the fitted values into `screenShareConfig`: the saved choice is the user's, so a strict server caps this stream without lowering the next one. Only a click in the controls saves.

**Enforcement is client-side only.** The media program passes on what a client sends, whatever its bitrate, size or frame rate, so a modified client can go beyond these caps.

### Start flow — `ScreenShareSetup` (stage, then publish)

Every screen share starts from one screen, `ScreenShareSetup` (mounted once in `App.tsx`, opened through `screenShareSetupStore`). The control-bar button, the keybind, the mobile call screen and "Change stream" on the local tile all open it; nothing calls capture directly.

The pipeline in `utils/screenShare.ts` is **stage → publish**:

| Step | Function | What happens |
|------|----------|--------------|
| Stage | `stageScreenCapture()` | `getDisplayMedia()` with constraints built from `screenShareConfig`. Returns a live but **unpublished** `MediaStream`, previewed in the setup screen. Browsers open their native prompt here, so it must run inside a click. |
| Tune | `applyStagedCaptureConfig(stream)` | Re-applies resolution/frame rate/content hint to the staged track when the config changes. Local only, the reason quality can be adjusted after picking. |
| Send | `publishScreenShare(media, stream, { sourceId, pickerMode })` | Sends the video as `screen` and, when System Audio is on at Start, the audio track if present as `screen_audio`. Audio captured while the toggle is now off is not sent: it is stopped where the desktop app can capture it again, and set aside elsewhere. Sets `isScreenSharing`. |
| Cancel | `stopStagedCapture(stream)` | Stops the staged tracks. Closing the setup screen never sends a frame. |

The card is a fixed, near-viewport `glass-modal` surface (viewport width minus 6 rem, capped at `max-w-6xl`, 88 % of the app-scaled height) so the layout never jumps with its content. Where the app lists sources, a segmented control under the header switches **Screens / Windows** (with a window search field on the Windows tab). Browsers and system-picker mode have no such control: their picker decides, and the stage reports what came back instead. The source area is a **stage**: the app's thumbnail grid, or in browsers and system-picker mode an empty stage (monitor illustration, "Choose screen" button) that becomes the full-size live preview once staged.

**What was captured.** The ready bar's kind and name come *only* from a tile the app enumerated and the user clicked (`isScreen` → "Screen" / "Window", plus the source name). Nothing is read off the captured track: `MediaTrackSettings.displaySurface` looks like the right source for this and is not — Firefox omits it, and Electron on a Wayland portal session reports `window` for a whole monitor — and Firefox's `track.label` names a monitor after picking a window there. A confidently wrong label is worse than none, so browser and portal captures show the plain "Ready to go live" and let the live preview, which is the ground truth everywhere, speak for itself.

**Phones** get `ScreenShareSheet` instead of the card, because there is no source to choose: a bottom sheet with a hint, the settings folded away, and one "Start stream" button that captures and publishes at once, right after the system's own question. Declining that question leaves the sheet open; closing it aborts a pending capture. `fitLimitsToDevice()` hides the resolutions and frame rates the phone cannot capture.

The quality panel is a **drawer** that slides in over the stage from the right with a scrim. It opens from the **Stream settings** button in the footer's action pill (icon + label, icon-only in a narrow window, next to Cancel / Start) or from the footer summary line; its own close button, the scrim, and Escape (before the screen) close it. It starts collapsed on every open.

Source picking differs by platform, the rest of the screen is identical (drawer, summary + Cancel/Start in the footer):

- **Electron, current desktop:** the renderer lists sources up front via `getScreenSources()` (IPC `get-screen-sources`). Clicking a tile sends `preselectScreenSource(id, shareAudio, { forceSdr })` (IPC `screen-share-preselect`; old hosts ignore the optional argument) and then calls `getDisplayMedia()`; the main process's display-media handler answers from the preselection without prompting. Double-click on the staged tile starts.

  One source is staged on open without being asked, chosen by `pickAutoStageSource()` (`utils/screenShareSources.ts`): the source shared last time if it is still in the list, otherwise the machine's only screen, otherwise nothing. `voiceStore.lastScreenShareSourceId` is persisted and written on a successful **Start**, not on a pick, so a capture the user backed out of is not what comes up next time; a browser or portal capture has no id of ours and stores `null`. Screen ids (`screen:0:0`) survive a restart, window ids (`window:12345:0`) are session handles and stop matching, which is the fallback rather than a failure. A remembered window switches the grid to the Windows tab so the highlight sits where the preview does. Staging publishes nothing, so this costs the user only the preview being ready.
- **Electron, older desktop (no `getScreenSources`):** the "Choose" card calls `getDisplayMedia()`; the main process pushes its source list (`onScreenShareSources`) and the grid appears inline; a tile click answers the in-flight request with `selectScreenSource(id)`. Kept because the desktop app loads whatever web client its instance serves, so version skew in both directions is real.
- **Electron, system picker (`getScreenSharePickerMode()` → `'system'`, i.e. a Wayland session):** the compositor's screencast portal picks. Listing sources would open the portal on every open, so nothing is enumerated; the "Choose" card (hint: "Your system will ask…") calls `getDisplayMedia()`, the main process enumerates inside the request, the portal returns the single chosen screen or window, and main answers with it directly (no one-tile grid). The renderer sends `setScreenShareAudioPreference(shareAudio)` ahead of the request since no tile carries it. One source per share is inherent to the portal; there is no app-wide grant.
- **Browser:** the "Choose" card calls `getDisplayMedia()` and the browser's prompt does the picking. Chrome and Firefox show their "sharing" banner from this moment even though nothing is published until Start.

A `shareAudio` change after staging is honoured at Start where it can be: turned off, the staged audio is not sent; turned on, the desktop app adds loopback audio right after Start when the capture came from a tile it listed in picker mode `'app'` (`canAddScreenShareAudioLater(selectedId, pickerMode)`). Only where that does not apply (browsers, system-picker and prompted desktop captures) does the screen show the re-pick note. `handleStart` passes the tile's id and the picker mode to `publishScreenShare` for that reason.

**One share, one end.** `utils/screenShare.ts` keeps the one live share (`live`): its capture, codec, number of sizes and audio. It outlives new connections, which `CallMedia` makes without asking. `endScreenShare(media)` is the only end, whoever caused it: the button or keybind, "Change stream", the stop bar of the browser or system, a shared window that closed, a server that does not allow it any more, or the end of the call. It takes back picture and sound, stops the captures and says so once with `voice_status`, which is how people outside the call hear of it (`MobileSpacesScreen`, `MobileVoiceJoinSheet`).

`voice_status` also carries the game room the client has open (`game`), which `broadcastVoiceStatus()` reads from `gameStore`. A sender that built the message by hand would leave it out and so report "in no game" ([games-platform.md](games-platform.md#rooms)).

**A share, not a track.** `participants[].isScreenSharing` says whether somebody's share is live. The tiles, the `stream_started` / `stream_ended` cues and the watcher set read that one field. For the own share it is `voiceStore.isScreenSharing`. For somebody else's it is kept by `RemoteShares` (`voice/participants.ts`):

| What is seen | The share |
|---|---|
| their `screen` track is there | is live |
| it is gone, and their `voice_status` says they stopped, or they left | is over at once |
| it is gone and nothing was said (sent anew with another codec) | is over after 2 s without a new track |
| it is gone while this client's own connection is away | waits for the connection |
| the media connection began anew | gets 10 s to appear on it: everybody comes back in their own time |

While a share is live, watching it, its volume and its mute stay as they are, and a new track is watched by itself. When it is over they are dropped, so a new share is never watched unasked. Stream state is keyed by the native account ID.

**Who watches.** The server tells a sender who watches its share (`watched`), so no client has to announce it. `ShareWatchers` puts it into `voiceStore.streamWatchers`: somebody appears at once and goes after 2 s, which covers a share sent anew. It is empty when the share ends.

`StreamQualityControls` is the shared quality panel (resolution, frame rate, content mode, codec, bitrate, system audio; it shows the effective config and saves only on click); `ScreenShareSetup` and `ScreenShareSettingsPopover` both render it.

### Control-bar entry point (`VoiceControlBar`, `VoiceControls`)

The screen-share button is the **only** control-bar entry to screen sharing and its settings; there is no separate "video quality" button. Its behaviour depends on `voiceStore.isScreenSharing`:

| State | Click |
|-------|-------|
| Not sharing | `handleScreenShareAction()` → `openScreenShareSetup()` → the setup screen above |
| Sharing | Toggles `ScreenShareSettingsPopover` anchored to the button, rendered with `onStopSharing` |

`ScreenShareSettingsPopover` takes an optional `onStopSharing` callback. When present it appends a full-width `bg-accent-rose` "Stop Sharing" button below the stats footer; the control bars pass it (they have no other stop control), while the local `StreamTile` context menu omits it because it already carries its own "Stop Streaming" item. Quality changes made from the popover apply mid-stream through `useCall`, which calls `updateScreenShare()` once per change, one after another.

Both control bars close the menu whenever `isScreenSharing` drops to `false`, so a share ended elsewhere (the OS "Stop sharing" bar, the keybind) never leaves a stale popover anchored to the button. The popover's click-outside listener ignores `mousedown` on its own anchor; the anchor's click handler is the sole owner of the open/close toggle (`ConnectionInfoPopover` follows the same contract).

### System Audio Loopback (`shareAudio`)

The "System audio" toggle in the quality panel adds a sound to the share. `stageScreenCapture` calls `navigator.mediaDevices.getDisplayMedia` with constraints from `buildCaptureConstraints`, which include `restrictOwnAudio: true` when the toggle is on and `audio: false` when it is off. In Electron, the `setDisplayMediaRequestHandler` callback (`packages/desktop/src/main.ts`) returns `audio: 'loopback'` to opt into Chromium's system-audio loopback path.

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

**Changing the toggle mid-stream.** `syncScreenShareAudio(media)` (`utils/screenShare.ts`) makes the share's sound follow `screenShareConfig.shareAudio`. `updateScreenShare()` calls it first on every config change while sharing. The picture is never touched, so the stream does not restart. Its state is `voiceStore.screenShareAudio` (not persisted, null while not sharing):

| State | Meaning | Toggle on | Toggle off |
|-------|---------|-----------|------------|
| `published` | sound is sent | nothing to do | sent no more; on the desktop app the track is stopped → `acquirable`, elsewhere it is set aside → `held` |
| `held` | browser or portal capture withdrawn by the toggle: still captured, sent nowhere | publish the set-aside track → `published` | nothing to do |
| `acquirable` | nothing captured; desktop app, source listed by the app (picker mode `'app'`) | `acquiring`: `preselectScreenSource(sourceId, true)`, a second `getDisplayMedia` answered by the main process without a picker, its video track stopped at once, its loopback audio published → `published` | nothing to do |
| `acquiring` | that second capture is in flight, bounded by `SCREEN_SHARE_AUDIO_CAPTURE_TIMEOUT_MS` (10 s) | switch shows on, disabled, with "Adding system audio…" | a capture that lands after the toggle went off is stopped on the desktop app; one that lands after the share ended, or after the timeout, is stopped |
| `unavailable` | nothing captured and no silent way to add it | switch disabled, with "can only be added when a stream starts" | nothing to do |

The desktop app stops the track on "off" because it can capture loopback audio again without a prompt, so the OS capture indicator goes away; browsers grant audio only together with a capture's own prompt (`getDisplayMedia` has no audio-only form), so there the track is kept aside to make "on" possible again. System-picker (Wayland portal, or a session guessed to be one) and prompted (older desktop) captures would open the picker again, so those shares are `unavailable` when they have no audio. Turning audio off always works on every platform. While a share is live the switch shows what the share sends (`systemAudioSwitch()` in `StreamQualityControls.tsx`), not the preference, so a browser capture whose picker had audio unticked reads off. If adding audio fails or times out, the preference goes back to off and a toast says so.

**The audio ends with the share**, whatever captured it, and a set-aside track is stopped too (`endScreenShare`). Audio whose source ends by itself goes through `screenShareAudioEnded(media)`, so the switch never reads on while nothing is sent.

Viewers who watch a share get its sound with it, also when it is added later: `WatchList` watches `screen_audio` for as long as they watch the share.

**Failure handling.** When loopback is not supported, Chromium rejects the entire `getDisplayMedia` request — the source-picker selection has already been consumed, so silently retrying without audio would re-prompt the picker. `stageScreenCapture` (`utils/screenShare.ts`) instead surfaces a warning toast directing the user to turn off system audio if their system does not support loopback. We do **not** auto-mutate the user's `shareAudio` preference.

---

## Video From Others (receive policy)

`WatchList` (`voice/watchList.ts`) is the one place that decides what is received. It
follows the store, the screen and what others send:

| Track | Received when |
|---|---|
| Microphone | always |
| Camera | not in `unwatchedCameras`, and the mode is not Audio only |
| Screen share video | in `watchingStreams`, and the mode is not Audio only |
| Screen share audio | in `watchingStreams` |

**How large.** `useCallVideo` is the `ref` of every `<video>` that draws somebody. It
reports the element's size (`voice/drawnPictures.ts`: longer side, device pixels, the
largest element if there are several), and the server sends the smallest size that fills it:

- Sizes are asked for in steps (160 to 3840), so dragging a window edge does not ask for
  each pixel. A share is asked for as if drawn twice as large, for its text.
- A new picture starts at 640 (camera) or 1920 (share), before it has a place on the screen.
- More is asked for at once, less only after 2 s: a layout that changes back must not blur.
- A picture without a place on the screen, and all of them 5 s after the window was hidden,
  go on at the smallest size. They are not stopped, so coming back needs no wait.

`receiveVideoMode` (Voice settings → "Video from others", persisted, per client)
is `normal`, `saver` or `audio`. **Data saver** asks for the smallest size of every
camera. Shares are not capped, since text in them would become unreadable.
**Audio only** receives no camera and no share video; a watched share stays
watched, its sound goes on, and its tile says that the video is off. A change
applies to the running call, and returning to Normal restores exactly what was watched.
A camera that is turned off and on stays off for a viewer who stopped watching it.

---

## Voice Grid Tiles

`deriveGridTiles(participants)` (`utils/gridTiles.ts`) turns the participant list into the tiles `VoiceGrid` renders, on desktop and mobile alike. Every participant gets one tile, keyed by account ID (`VoiceUser`), and every live share one more, keyed `${userId}:stream` (`StreamTile`), with one exception:

| Participant | Tiles |
|---|---|
| Not sharing | own tile (avatar or camera) |
| Sharing, camera off | stream tile only, `representsParticipant: true` |
| Sharing, camera on | own tile (camera) + stream tile, `representsParticipant: false` |

The camera test is `participant.isCameraOn` (a camera is sent), not a live video track: the count does not flap while a camera arrives, and a camera the viewer chose not to watch keeps its tile, which is where "Watch Camera" lives. The rule is the same for our own tile and for remote participants.

**A stream tile that stands for its sharer** carries what their own tile would have shown:

- **Speaking ring.** The tile's `ring-[3px] ring-status-online` (not edge-to-edge in fullscreen, like `VoiceUser`), and on the "Watch Stream" placeholder the pulsing ring around the avatar.
- **Voice badges.** `VoiceStatusBadges` / `useVoiceStatusBadges` (`components/voice/VoiceStatusBadges.tsx`), the same component `VoiceUser` renders: mic off and deafened (amber when the space enforces them, rose otherwise), camera (never on a merged tile, whose camera is off by definition) and locally muted. Over the video they sit at the right of the bottom caption, as on `VoiceUser`. The placeholder hides that caption so it never covers the Watch button, so there they join the top status row (`stream-tile-voice-badges`).
- **Context menu.** `buildParticipantMenuItems(userId, channelId)` (`voiceMenuItems.tsx`, also what `VoiceUser` opens): moderation, Mute User and user volume, then a separator, then the stream items. Same conditions as `VoiceUser`: a remote participant, inside a voice channel. On our own merged tile the menu stays the own-stream one (Stop / Change / Quality); our own tile never had a menu.

**Focus follows the person.** `findFocusedTile(tiles, focusedParticipantId)` also resolves a participant's own key to the stream tile standing for them, and `VoiceGrid` rewrites `focusedParticipantId` to that tile's key: someone focused who starts sharing with the camera off stays focused, now on their stream. A focused merged tile stays focused while not watched (its placeholder, large, with the Watch button), as their own tile would. A stream tile beside a camera tile keeps the older rule while docked: focus is dropped once its video is not live. A focused stream tile that disappears (the share ended) drops the focus.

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

Mobile (`MobileVoiceFullScreen`) renders the **same** `VoiceGrid` component as desktop. There is no mobile-specific tile component — the rendering, attach/detach, adaptive-stream subscription, focused-publisher layout, and context menus all come from the shared `VoiceGrid` / `VoiceUser` / `StreamTile` pipeline. The only mobile-specific addition is auto-focus on the first live screen share of someone else (so phone users don't have to discover tap-to-focus).

See `docs/systems/mobile-ui.md` → "MobileVoiceFullScreen" for the auto-focus state machine, control-bar wiring, and layout sizing.

**Why the shared component path matters.**

- Local camera preview: `VoiceUser` attaches the local participant's `videoTrack` to a `<video muted>`. Mobile gets the self-preview "for free".
- Remote cameras: the painted tile size decides which size the server sends ("Video From Others"). No mobile-specific bitrate clamp is needed.
- Screen-share: received only after the user taps "Watch Stream". Mobile auto-focus never watches by itself: it needs a live screen track, so it focuses the share once the video the user asked for arrives.
- Mute / deafen / speaking-ring overlays, watch/unwatch controls, local mute, volume sliders — identical between mobile and desktop.

**Screen-share button wiring on mobile.** `MobileVoiceFullScreen`'s screen-share button calls `handleScreenShareAction()` from `utils/voiceActions`, **not** `voiceStore.toggleScreenShare`. The store action only flips the `isScreenSharing` boolean and never captures anything. The canonical `handleScreenShareAction` is shared with desktop's `VoiceControlBar` and the keybind manager; idle it opens `ScreenShareSetup`, live it calls `stopScreenShare(media)`, which broadcasts the new voice status itself. `isScreenCaptureSupported()` decides whether the sheet can start a share: the Android app uses its own capture bridge (`platform/androidScreenShare.ts`), a browser needs `getDisplayMedia`. Without either, as in iOS Safari, the sheet says that sharing is not supported.

---

## Call Layouts and Tile Arrangement

On desktop the user picks how the tiles are laid out (`VoiceLayoutButton`, in the voice header of a channel and of a DM call) and moves them by drag and drop. All of it is local to their own screen: nothing is sent, and nobody else's view changes.

| `voiceStore.voiceLayout` | Layout |
|---|---|
| `grid` (default) | Every tile the same size (`TileGrid`) |
| `stage` | The tiles on the stage large, the others in a strip below (`VoiceStage` + `MembersStrip`) |
| `stage-side` | The same with the strip on the right |

Clicking a tile still focuses it (`focusedParticipantId`), which covers whichever layout is chosen; leaving the focused view returns to it. On a stage layout a button inside a tile ("Watch Stream") does not focus the tile, so several streams can be watched side by side. The focused view keeps its strip at the bottom in every layout.

**State.** `voiceLayout` is persisted. `tileArrangement` (`tileOrder`, `stagedTiles`) is not: tile keys only mean something inside one call, so it is cleared wherever `focusedParticipantId` is, and when the channel or DM call changes. `utils/tileArrangement.ts` holds the rules, as pure functions over the derived tiles:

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

- **Corner button.** In the grid it sits top-right of the qualifying tile, revealed on hover (always shown on `hover:none` / `any-pointer:coarse`, and on keyboard focus). In focus mode it sits left of the Grid button in the `focused-tile-actions` cluster, which carries the fullscreen fade and `data-voice-chrome` for both buttons, and shows the exit icon while fullscreen. `StreamTile`'s `hasFullscreenAction` moves the status badges left to clear it (`right-10` in the grid; in focus mode `right-36` instead of `right-24`, or `right-40` instead of `right-28` over the fullscreen video).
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
even before a remote screen track attaches. Game focus and docked/mobile grids
retain their original layout.

**Video-only grid:** `hideNonVideoParticipants` is a device-local, opt-in voice
preference shared by both desktops and the mobile call header. It filters the
grid and focused strip without modifying call counts, permissions, audio or
subscription intent. A published share remains watchable before its track
attaches. Enabled cameras are shown unless the viewer stopped watching that
native account's camera. Game tiles are never filtered out. Focus on an excluded tile
clears, and the empty view offers a way to show all participants again.

Both overlays are revealed by **pointer movement** and hidden again after `POINTER_REVEAL_IDLE_MS` (2.5 s) of stillness, via `hooks/usePointerReveal`. `MainContent` owns that state — it holds `voiceContainerRef`, which is the element the pointer moves over — and passes it to `VoiceControlBar` as `revealed`.

This deliberately is **not** `group-hover/voice`, which is what it was until the idle behaviour was added. Hover is geometric: it asks whether the pointer is inside the box. Fullscreen makes `group/voice` the whole viewport, so hover is true wherever the pointer is, both overlays sat at `opacity-100` permanently, and the header band covered the top of the stream with no way to dismiss it short of moving the pointer out of the window. Idle is a question about time and needs a timer.

An overlay carrying `data-voice-chrome` (the `VOICE_CHROME_ATTR` export) holds the reveal open while the pointer rests on it, so stopping on a button to aim does not pull it away. Because the bands are `pointer-events: none`, this only ever matches through the buttons that opt back in — resting over the transparent part of a band still times out, which is correct. An open screen-share or own-view menu pins the control bar for the same reason, since its popover hangs off it.

The docked (non-fullscreen) layout keeps plain `group-hover/voice` and ignores `revealed`. There hover is the right model: the voice surface is a panel with sidebars beside it, so leaving it is something the pointer can actually do. In fullscreen, devices without hover or with any coarse pointer (including hybrid touch laptops) keep both overlays visible. `focus-within` keeps them reachable by keyboard in either layout.

**Cross-browser API fallback.** iOS Safari (and iPadOS pre-16.4) does not implement the standard `Element.requestFullscreen()` on generic elements, so the enter-fullscreen effect probes for the API in this order:

1. `el.requestFullscreen()` — standard
2. `el.webkitRequestFullscreen()` — older WebKit (some iPads, older Safari)
3. Silent fall-through — pure iPhone Safari has neither API on a `<div>` (only `HTMLVideoElement.webkitEnterFullscreen()` works, which we cannot use for the multi-tile voice container)

When neither native API is available the effect returns without throwing; the `voiceFullscreen` flag still applies `h-screen` to `voiceContainerRef`, which acts as the in-page maximize fallback (header and control bar float and fade as in real fullscreen, the chat panel stays if open). The exit path mirrors this with `document.exitFullscreen()` → `document.webkitExitFullscreen()` → no-op. Both paths are wrapped in try/catch so a Promise rejection (e.g. user cancels via Esc mid-transition) does not surface as an unhandled error. The `fullscreenchange` listener is registered for both `fullscreenchange` and `webkitfullscreenchange`. Before this fallback, calling the missing API directly threw `TypeError: requestFullscreen is not a function` on iPhone Safari, which surfaced as a full-screen error overlay when an iPhone user crossed the 768 px desktop breakpoint in landscape mode.

**Overlay portals:** While fullscreen is active the browser's Fullscreen API renders only descendants of `voiceContainerRef`. Every overlay reachable during a call (context menus on `StreamTile`/`VoiceUser`/`VoiceChannel`, tooltips on the control bar, `ConnectionInfoPopover`, `ScreenShareSettingsPopover`, `OwnViewControl`, `VoiceLayoutButton`, `StreamWatchersBadge`, `ConfirmDialog` invoked from voice context-menu actions, `ScreenShareSetup`, the call chat panel's desktop pickers `InputPopover` (emoji/GIF/sticker), `MentionPopover`, `CommandPopover` and `ReactionPickerPopover`, and the root-mounted dialogs the chat panel opens, `ImagePreview` and `UserProfileModal` ("View full profile" from a profile card)) portals through `usePortalContainer()` so it lands inside the fullscreen element. Adding new overlays that can be opened from inside the call must follow the same contract — see `docs/systems/design-system.md` Surface Material Tiers.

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

The share's sound is sent as Opus stereo at 128 kbit/s, without DTX.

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

Configuration comes from `resolveVoiceGateConfig({ enabled, thresholdDb, pushToTalk })`, pushed by `useCall` through `AudioManager.setVoiceGate()` (kept and passed as `processorOptions` if the node is not loaded yet):

- **Disabled (default):** `gating: false`, the signal passes untouched; the detector still runs at `SPEAKING_THRESHOLD_DB` (-50 dBFS) for the local speaking ring.
- **Enabled:** `gating: true` at the user threshold (-100…0 dBFS, default -50). Below it the published track carries digital silence.
- **Push-to-talk set up (`pttActive`):** gating off, user threshold kept for the ring. Holding the key is an explicit decision to transmit; PTT itself mutes on release.

Running on the audio thread, the gate keeps its timing when the page is hidden and main-thread timers are throttled. `AudioManager.getVoiceLevel()` returns the last report (null while the worklet is not running) and `onVoiceLevel(cb)` subscribes; a context that leaves `running` resets the level to silence so no stale "active" survives.

**Settings UI:** Settings → Voice → Input Device: a "Voice activation" toggle and `VoiceLevelMeter`, a dBFS meter fed by the gate's reports with the threshold as a draggable range input over it (amber below, green while the detector is open). The meter and the ring read the same measurement that opens the gate.

### Speaking indicator (`SpeakingDetector`)

The server reports nobody as speaking. `SpeakingDetector` polls every 50 ms and writes `speakingParticipantIds` / `speakingUserIds`:

- **Local:** the gate's `active` flag (its own 300 ms hold). The ring lights exactly when the gate transmits. Fallback while the worklet is unavailable: the `analyser`, measured like a remote.
- **Rendering:** a tile or row subscribes to its own person only (`speakingUserIds.has(id)`), never to the whole set: someone speaks almost all the time.
- **Remote:** one unconnected `AnalyserNode` per audio track (`fftSize` 2048, ≈43 ms, covering most of each poll), read with `getFloatTimeDomainData`, RMS in dBFS against `SPEAKING_THRESHOLD_DB`, 5-poll (250 ms) hold.

**Diagnostics polling:** `subscribeTrackStats` (`hooks/useTrackStats.ts`) runs
one poller while anything reads it: each stream tile that is on screen and
live, the open connection inspector and a running stats recording share it,
and it stops with the last of them. The poll interval is 2 s (raised from 1 s when
the poller became shared), so the connection inspector refreshes at that rate
and the health debounce below spans roughly six seconds of degradation. Tiles consume the shared snapshot and apply the
three-bad-sample / five-stable-second debounce independently, avoiding a full
PeerConnection scan per tile. Publisher CPU attribution is available on the
publisher from outbound stats. The connection quality is this client's own, rated from its
round trip and loss (`voice/connectionQuality.ts`); that of the others is not known.
The inspector's protocol row names a relay when one carries the call, with how it
is reached: `tls (relay)` is TURN over TLS, the slowest way for a game.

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

**Camera quality** (`buildCameraOptions()`, `utils/camera.ts`): the server's camera policy (`streamingLimits.camera`) fitted to the saved `cameraConfig`; in `fixed` mode the policy's default applies alone. Until the policy loads, 1280x720 at 30 fps and 2 Mb/s. Codec: see "Camera encoding".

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

The microphone that is sent is a *clone* of `AudioManager`'s `MediaStreamAudioDestinationNode` output, so the end of a call stops that clone but never the upstream `getUserMedia` capture (`AudioManager.currentStream`) that feeds the Web Audio graph. Without an explicit release, the browser tab and OS keep the microphone flagged in-use after the user leaves the call.

`AudioManager.releaseInputStream()` closes that gap: it disconnects `inputSource`, detaches each capture track's `onended` handler and `.stop()`s it, nulls `currentStream`, resets `currentInputDeviceId` to `'default'`, and bumps `streamGeneration` so the next join re-acquires instead of short-circuiting. The `AudioContext` and master bus are left intact so sound effects keep working.

`callSession` calls it whenever a call ends: leaving, losing the seat, a failed join, giving up after a long absence, and unmount. Leaving before anything was joined releases a pre-armed microphone too.

Moving to another call deliberately **keeps capture warm** for the immediate rejoin; releasing there would defeat the `joinVoiceChannel` mic pre-arm and risk the iOS gesture-window hang. Reconnecting does not release capture.

A separate input-release generation invalidates acquisitions queued or in flight before leave. Queued jobs are skipped; a late `getUserMedia` result is stopped immediately rather than attached to the graph. A stale denial is not cached for the next call. The browser permission prompt itself cannot be cancelled. New requests after release remain valid and reuse the existing serialized acquisition chain. `useCall` checks after each await that its call is still the current one, so an abandoned effect cannot open or send a microphone after leaving.

---

## Audio Device Selection (Microphone & Speakers)

Users pick mic and speaker devices in two surfaces:
1. **User Settings → Voice & Video** (`AudioInputSection.tsx`, `AudioOutputSection.tsx`) — full picker with input volume, live level meter, output volume, and a "Play test sound" button.
2. **Bottom-left UserArea quick popups** (`ChannelSidebar.tsx UserAreaPanel`) — opened by the caret buttons next to mute (input picker) and deafen (output picker). Same picker UX, more compact.

Both surfaces are backed by the shared `useAudioDevices()` hook. The store fields `inputDeviceId` and `outputDeviceId` (both `string`, default `'default'`) are persisted in `voiceStore`.

### `useAudioDevices()` hook (canonical enumeration)
- Mirrors `VideoSection.tsx`'s permission/enumeration/devicechange pattern.
- Mount-time probe: `watchMediaPermission('microphone')` (`platform/mediaPermission.ts`: the Android shell, else the Permissions API). **Never auto-fires `getUserMedia`** — that requires an explicit user gesture via the returned `requestPermission()`.
- States: `unknown` → `granted` | `prompt` | `denied`. Lists are populated only in `granted`.
- Refreshes both `inputs` and `outputs` on every `devicechange` event.
- Output devices are gated behind microphone permission (no separate output permission exists in browsers).
- Returns `inputLabels` / `outputLabels` maps with disambiguation suffixes for duplicate names (e.g. `"USB Audio (1)"`, `"USB Audio (2)"`).

### Output routing — `AudioContext.setSinkId`
All audio (remote voice, screen-share audio, sound effects) flows through `AudioManager`'s master bus → `AudioContext.destination`. Output device switching is therefore done via `AudioContext.setSinkId(deviceId)`, never via media elements. Safari < 17 lacks `setSinkId` on AudioContext — `AudioOutputSection` detects this (once a real context exists) and falls back to OS default with an explanatory note.

The shared graph is reused but suspended after 1.5 seconds without a call,
remote track, microphone capture or playback. Idle gestures and input-gain
changes do not create or wake the graph. The near-silent Safari keep-alive
oscillator runs only for voice sessions. Connection attempts own independent
holds so teardown from an older attempt cannot drop a newer call's hold.
Playback that starts during a pending suspend queues a resume immediately,
preserving the user gesture where one is available.
When Safari interrupts an active call, foreground return or the next gesture
can recover the graph. Concurrent recovery attempts share one bounded wait
so an unresponsive browser does not stall the move to another call.

**Mobile platforms with no per-element output routing (iOS Safari):** `AudioOutputSection` feature-detects `'setSinkId' in HTMLMediaElement.prototype` at module load (cached). When false, the entire section is hidden — no header, no fallback copy. iOS users adjust audio routing via OS controls (Bluetooth menu, Control Center) and do not expect per-app output selection. Android Chrome ≥ 110 supports `setSinkId` and renders the picker normally. The detection runs before any hooks via an outer wrapper (`AudioOutputSection` → early-return-`null` → `AudioOutputSectionInner`) so the inner component's hook order remains stable.

### Touch-close on device pickers
The Audio Input, Audio Output, and Video device dropdowns (`AudioInputSection.tsx`, `AudioOutputSection.tsx`, `VideoSection.tsx`) all listen for both `mousedown` AND `touchstart` (`{ passive: true }`) when implementing click-outside-to-close. iOS Safari does not synthesize `mousedown` reliably from a single tap; without the `touchstart` listener, mobile users would have to tap twice to dismiss an open popover.

### Input pipeline
Input device changes flow through `AudioManager.setInputDevice(deviceId)` (serialized chain). `useCall` takes a fresh track (`getFreshTrack()`) when the pipeline was rebuilt (`getStreamGeneration()`) and puts it in the place of the old one with `replaceTrack`: nobody else notices. A changed volume touches only the pipeline.

### Hot-plug seamlessness
The global `devicechange` handler (`hooks/useAudioDeviceChanges.ts`, mounted by `AppLayout`) does four things on every event:
1. **Prune** persisted IDs that no longer exist (`pruneStaleDevices`). A speaker reset this way during a call is announced: "Speaker disconnected — switched to system default". A lost microphone is announced by the recovery below.
2. **Follow the system default microphone** when `inputDeviceId === 'default'` and the `default` entry of the device list changed (`systemDefaultInput`: its label and `groupId`). Chromium does NOT migrate an existing `getUserMedia` track to the new default. With a live capture, `AudioManager.reacquireDefaultInput()` opens the new device, then swaps it into the graph and stops the old one; the track that is sent is a clone of the graph's output, so it goes on. If the new device cannot be opened the old capture stays. In a call without a capture (no microphone was connected), `setInputDevice('default')` opens the one that appeared, unless permission was refused. Plain `setInputDevice('default')` does nothing while the default already is the live input.
3. **Re-apply** `setSinkId('')` when `outputDeviceId === 'default'`, for the analogous reason.
4. **Toast** on a *new* `audioinput` group appearing (debounced 1s, deduped by `groupId` for 30s). Toast is informational ("AirPods Pro detected. Choose it in Voice settings to switch.") — never auto-switches; auto-switch would be a privacy/UX regression for users who deliberately keep a non-default device selected.

### Mic-track-loss recovery
The published mic track is a *clone* of `AudioManager`'s `MediaStreamAudioDestinationNode` output (see `getFreshTrack()`), and a destination-node track does not end on upstream loss — it just outputs silence. So the published track's `onended` is the wrong signal. Instead, `AudioManager` installs `onended` on every track of the upstream `getUserMedia` stream and exposes a subscription API:

- `AudioManager.onInputTrackEnded(cb)` — subscribers receive a `'unplug' | 'revoke' | 'unknown'` reason hint and probe `getUserMedia` themselves to classify.
- Deliberate replacements (`setInputDevice`, `setRnnoiseEnabled`, `setVoiceProcessing` re-init) detach the per-track listener BEFORE calling `.stop()` and null `currentStream` immediately, so subscribers are never notified for non-loss events. A surviving listener (e.g. attached by a future external caller) bails via the `this.currentStream !== stream` check.

`useCall` subscribes to this signal during a call. It probes `getUserMedia` for the chosen device:
   - It opens → `setInputDevice(deviceId)` and the fresh track takes the place of the old one, without a word.
   - `NotAllowedError` → `"Microphone permission was revoked"` (warning toast).
   - Missing (`isMissingDeviceError`) with non-default device → set store to `'default'` and toast `"Microphone disconnected — switched to system default"`. The change of the setting opens the default one.
   - Missing on default → `"Microphone disconnected"`.
   - Other → `"Microphone could not be restored"`.

A device asked for by exact id is missing with `NotFoundError` when no microphone is left and with `OverconstrainedError` when others are. `isMissingDeviceError` (`utils/mediaErrors.ts`) covers both, here, in the mic pre-arm, in `useCall` (a join with a saved microphone that is gone falls back to the default) and for the camera.

### A muted microphone
Nobody hears the microphone while the person is muted or deafened by themselves, the space or a permission, in the AFK channel, with push-to-talk released, or listen-only. `useCall` tells `CallMedia.setMuted()` first of all and without waiting for anything: the track is off before the next packet, whatever the connection is doing, and a track that takes its place is off too. A microphone is not opened for somebody who joins muted, only when they unmute.

### Privacy gate — never auto-fire `getUserMedia`
The `useAudioDevices` hook only calls `getUserMedia` from the explicit `requestPermission()` action. Opening a picker never does, so it does not flash the mic indicator.

### Resolved-default hint
When `inputDeviceId === 'default'` and a stream is active, `AudioInputSection` shows a `Currently using: <label>` subline. It reads the live capture from `AudioManager.getActiveInputTrack()`, follows it through `onInputTrackChanged`, and finds the listed device it records from with `findActiveInputDevice` (`utils/activeInputDevice.ts`): a default capture reports the id `default`, so the device is matched by group, then by label. This makes the "default → which device?" indirection visible to the user.

---

## Camera Device Selection

Users pick a camera in **User Settings → Voice & Video → Video**. Selection is persisted in `voiceStore.cameraDeviceId` (`string | null`; `null` = "let the browser pick when it is turned on next").

### Store field
- `cameraDeviceId: string | null` — persisted via `partialize`. No persist-version bump was needed when it was added: the existing merge `{ ...currentState, ...persistedState }` hydrates absent keys from `initialState` automatically.
- Sister action: `pruneStaleDevices()` — sweeps mic, speaker, and camera persisted IDs, resetting any that aren't present in `enumerateDevices()`. Skips a kind whose enumerated set has no non-empty deviceIds (Firefox/Safari pre-permission obscures IDs and we cannot distinguish stale from obscured). Called from `useAudioDeviceChanges` on mount and on every `devicechange` event. Returns which of the three it reset.

### Camera enable path (canonical)
`utils/voiceActions.handleCameraAction()` is the **sole** camera-toggle path — voice-bar button, mobile button, and keybind all call it. It publishes through `publishCamera()` (`utils/camera.ts`), which applies the server's camera quality and the source from `resolveCameraSource()`. Actions run one at a time and a tap while the camera opens is ignored; a failure is reported by its cause (`describeCameraProblem`).

### Camera encoding
Always VP8, in up to three sizes (`cameraEncodings`, `voice/encodings.ts`): full, half and quarter from 960 pixels on the longer side, two sizes above 480, else one. Every browser encodes several sizes of VP8 without depending on what a video chip accepts, and a viewer with a weak connection gets a smaller picture instead of a frozen one. When this computer or its upload cannot keep up, the picture loses size before it loses frames.

### Front and rear camera
Phones and tablets (`usesCameraFacing()`) choose a side, not a device: `voiceStore.cameraFacing` (`user` or `environment`, persisted), and `cameraDeviceId` is ignored. On Android the main lens of that side is preferred, as `facingMode` alone may open the ultra-wide. The rear camera is never mirrored.

`selectCameraFacing()` is the only way to change side. With a live camera it calls `switchCamera()`, which puts the new capture in the place of the old one, so viewers keep it. If the new side does not open, it goes back to the previous one; if that fails too, the camera turns off. A phone's camera is tried twice (`withCameraRetry`), the second time after 400 ms at 640×480, because Android releases a lens late and some phones refuse a size they list. Whoever draws the own camera gets the new track through `participants`.

### Hot-swap mid-call
Desktop only; phones use `selectCameraFacing()` above.

`useCall` compares the camera that is sent with `cameraDeviceId` and calls `switchLiveCamera()` when they differ. `switchCamera()` opens the new device beside the old one and swaps them; if both do not open at once, the old one is closed first. If the new one does not open, the setting goes back to the device that is still live, or the camera turns off; toast `"Could not switch camera"`. The `null` ("Auto") target is intentionally a no-op: it never takes a live camera away.

A changed quality is applied to the running capture and encoder (`requestCameraQuality`). Only when the number of sizes changes is the camera sent anew, from the same capture.

### Track-end detection
A live camera is watched for its end (`watchForLoss`, `utils/voiceActions.ts`). Stopping a track ourselves fires no `ended`, so it means the device or the permission went away. The chosen camera is probed (`openCameraPreview()`) to tell why: `NotAllowedError` → `"Camera permission was revoked"`; missing (`isMissingDeviceError`) → `"Camera disconnected"`; other → `"Camera unavailable"`. Then the camera is turned off and `voice_status` says so.

### Two-mode preview (in `VideoSection.tsx`)
| Mode | Triggered when | Source |
|---|---|---|
| In-call | A camera is sent | Attach its `MediaStreamTrack` to the preview `<video>` |
| Pre-call | No call, or no camera in it | Open a `getUserMedia({ video: { deviceId } })` stream for the selected device |

Mode is reactive on `isCameraOn` changes. Pre-call streams stop on tab hide (`visibilitychange`), modal close, panel switch, and component unmount; in-call attaches detach the same way but the camera keeps running.

**Privacy: dormant-by-default.** The pre-call mode never auto-starts. On section mount, `watchMediaPermission('camera')` (`platform/mediaPermission.ts`: the Android shell, else the Permissions API) reports the permission state without firing the camera. The preview tile is dormant (placeholder + "Click to test camera" overlay) until the user explicitly clicks it, or until the prompt-state CTA button triggers `getUserMedia` (which both grants permission and opens preview in one step). Rationale: macOS holds the camera LED on for ~2s after release, so any incidental `getUserMedia` call (probe, transient mount) flashes the LED — a privacy/UX defect. The only entry points to `getUserMedia` are explicit user gestures: dormant-tile click, prompt CTA, "Try again" in the denied banner, and dropdown change while preview is already running.

### Mobile pre-join preview (in `MobileVoiceJoinSheet.tsx`)
The mobile bottom-sheet voice-join flow exposes the same dormant-by-default camera preview pattern as `VideoSection`'s pre-call mode. When the user taps a voice channel on `MobileSpacesScreen`, the join sheet opens with a 16:9 preview tile. The tile starts dormant ("Tap to preview camera") — never auto-fires `getUserMedia`. Tapping the tile, the prompt-state CTA, or "Try again" after a denial calls `openCameraPreview()`, which opens the chosen side on a phone and the persisted `cameraDeviceId` elsewhere.

Lifecycle is hard-bound to the sheet:
- **Arm:** explicit user tap inside the sheet (any of the entry-point buttons).
- **Disarm:** sheet close (any path: backdrop tap, close button, channel switch, Join Voice tap which transitions to the in-call flow). The single source of truth for "camera off when sheet closes" is the cleanup effect on the component's unmount — the parent (`MobileSpacesScreen`) removes the sheet, the cleanup runs `stopPreview()`, and tracks are stopped + `srcObject` cleared.
- **Tab-hide:** matches `VideoSection` — release on `visibilitychange === 'hidden'`, no auto-resume; user must re-tap.
- **Camera switch:** while the preview is live and more than one camera exists, a button on the tile moves to the next one (`useCameraSwitch`, the same hook as the in-call pill). The choice is kept and carries into the call.

The `<video>` element is set up identically to `VideoSection` for iOS Safari compatibility: `autoPlay playsInline muted` attributes on the element, `srcObject` set after the `await getUserMedia`, and a defensive `videoEl.play().catch(() => {})`. iOS Safari requires `autoPlay` because the user-gesture context expires across the await — `play()` alone fails silently.
