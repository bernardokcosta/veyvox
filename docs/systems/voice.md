# Voice, video and calls

A call has two halves. The server decides who sits where and who may send what, and passes sound and
pictures on without looking into them. The clients decide how something is encoded, what they ask
for and how it sounds. What the media connection does is told to
[diagnostics](diagnostics.md) without people, rooms, devices or addresses.

| Where | What |
|---|---|
| `crates/services/src/voice/` | seats, permissions, calls in direct messages, moderation |
| `crates/media/` | the media program `veyvox-media`, on mediasoup |
| `crates/protocol/src/{voice,media}.rs` | the messages |
| `crates/call/` | a call as pure rules: joining, staying, what is sent and asked for, how good. Every client has it |
| `crates/call-host/`, `crates/rtc/` | the program `veyvox-call`, which does it on computers with libwebrtc. On Android the same code is threads of the app |
| `crates/audio/`, `crates/video/` | devices, mixing, capturing, hardware encoders and decoders |
| `crates/voice/`, `crates/worklet/` | what is done to a microphone: noise, volume, gate. In browsers too |
| `crates/web/src/calls/` | the same calls with the WebRTC of the browser |
| `crates/ui/src/calls/` | all that is seen of a call |

---

## How a client is built

Everything about a call goes over the one WebSocket. Sound and pictures go over two WebRTC connections
to the media program, one for sending and one for receiving. There is no token and no second signalling
connection. The events are in [websocket.md](websocket.md#calls); what is inside of `voice_media` is in
`crates/protocol/src/media.rs`.

```
screens (crates/ui) ─ Session (crates/call) ─ Engine ─┬─ veyvox-call: libwebrtc   Windows, macOS, Linux
                          rules, no I/O               ├─ the same in threads      Android
                                                      └─ WebRTC of the browser    web
```

- **`Session` decides, an engine obeys.** `Session` gets what the person does, what the server says, what
  the engine tells and the time. It answers with messages for the server and orders for the engine. It reads
  no clock and opens no device, so its rules are tested without either.
- **What should be is kept apart from what is.** Every `ready` of the server makes new connections and sets
  up again everything that should be: what is sent, what is watched, who is muted.
- **`veyvox-call` is a program of its own**, because drivers of graphics cards and sound cards run in it. If
  it ends, the app goes on, starts it again and tells it everything once more. Orders go over its input,
  news over its output. Films and songs are played by a second one.
- **Pictures stay on the graphics card where they can**: from the capture to the encoder, and from the
  decoder to the window.
- **A picture is made exactly as large as it is drawn**, in any window on any screen, and never larger than
  it is. How large that is comes from the original picture and the room for it, never from what was drawn
  last: whole pixels are rounded, and asking by the result would ask for another size forever. The window
  keeps the last picture until the first one of another size is there.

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

## Joining and staying

1. The client sends `voice_join { channelId }`, then `voice_status`. If the socket is away it waits for it.
2. The server checks CONNECT and seats the person. There is one seat for each person: a seat elsewhere, or on
   another device, is given up.
3. The server works out what is imposed on them: muted or deafened in the space, no permission to speak.
4. It sends `voice_media { event: 'ready' }` with what is needed to connect. The client answers with `listen`
   and is connected.
5. The microphone is sent once it is open. Without a `ready` within 15 s the join has failed.
6. `voice_state_update { action: 'join', channelElapsedSeconds }` goes to whoever sees the channel.
   `channelElapsedSeconds` is how long somebody has been in there, worked out by the server, so a wrong clock of
   a client does not matter. It goes on when people come and go, and starts anew after the last one left.

**What somebody may send.** SPEAK allows the microphone and the camera, STREAM a share and its sound. In a
direct call everything is allowed. The server decides it for every `publish`, and takes a track away when the
permission goes (`track_removed`: the client turns the camera or the share off). A microphone without
permission is paused instead of refused, so it works as soon as the permission is there.

**One seat for each account.** Media events and `voice_status` count only for the session that has the seat. A
second device that joins takes it, and the first gets `voice_disconnected { reason: 'displaced' }`.

**Coming back.** When the WebSocket of a seat closes the person is not removed for 60 s, and their sound and
pictures go on meanwhile. Leaving, being disconnected or displaced, and a refused join end the seat at once.

| What happens | What the client does |
|---|---|
| The WebSocket is away and its session goes on (`resumed`) | nothing; sound and pictures never stopped |
| It comes back with a new `ready` | asks for its seat again (`voice_join`, or `dm_call_accept` in a direct call), then `voice_status`. The server answers with a `ready` for the media |
| A media connection breaks, or the network changes | ICE restart: the connection, its tracks and decoders stay. Up to four attempts of 4 s, 1 s after a mere gap, at once after a failure |
| It cannot be repaired | asks the server for a fresh start, at once and then after 2, 5, 10 and 30 s |
| The worker of the call ended | a new `ready` without anything before it: connects again and goes on sending and watching what it did, muted if it was |
| No worker runs, or the media program is away (`unavailable`) | shows "Reconnecting"; a `ready` follows when one runs again. The seat stays |
| Another device of the account takes the call | leaves it with a notice, and does not come back by itself |
| No socket for 3 minutes, as on a computer that slept | ends the call but keeps the channel selected, with Retry. A microphone must not open hours later |

- After a new `ready` the server's list says who sits where. If this account sits in another call, or still sits
  in this one although its own seat must be gone by now (60 s), another device has it, and it keeps it.
- A failed return keeps the channel or the call selected, and so does Retry when it fails. A first join that
  fails is given up, and `voice_leave` is sent.
- Questions about media that are open while the socket is away are asked again once the session goes on (`resumed`). A
  new session knows nothing of them, so it is asked for the seat and nothing else. An answer that is missing for
  10 s with a socket leads to a fresh start.

**Who sits where in a space that is new.** `ready` has it for all spaces. When members, roles or overrides of a
space change while somebody is in a call there, each member gets `space_voice_state` with the calls they can
see (`voice_access_changed` in `crates/services/src/voice/mod.rs`). It comes over the same connection as the
other voice events, so it cannot be older than one of them.

**Asking before a join** (Settings > Voice, off). A click on a channel then asks first, and a double click joins
at once. How long the first click waits for the second can be set from 100 to 1000 ms (250).

---

## Direct calls

`ringing` → `active` → gone. The rules are in `crates/services/src/voice/calls.rs`.

A call between two ends while it rings when either ends or declines it. Once it is active, hanging up takes only
that person out: the other waits five minutes for them before the call ends. A group call is shared: people come
and go, and it ends when nobody is left. Which kind it is, is decided when it starts (`Call::is_group`).

| Event | Between two | Group | Afterwards |
|---|---|---|---|
| `dm_call_start` | the call exists, 60 s begin | same | ringing |
| `dm_call_incoming` | to everybody but the caller | same | ringing |
| `dm_call_accept` | the first one seats both | same; later ones join | active |
| `dm_call_reject` | the call is gone, `dm_call_rejected` to all | the call remembers who declined, `dm_call_rejected` to them alone. When everybody but the caller has declined, it ends. Ignored from the caller and from whoever is in it | gone, or unchanged |
| `dm_call_end` | from the caller while it rings: gone, `dm_call_ended` to all. Active: they leave, and the other waits | from the caller of a call nobody joined: ends it. From somebody in it: they leave, and the last one ends it. From anybody else, in both kinds: as `dm_call_reject` | gone, or unchanged |
| 60 s passed | still ringing: gone, `dm_call_ended` | same | gone |
| One person alone for 5 min | gone, `dm_call_ended` | does not apply | gone |

- **Waiting** (`update_waiting`). The members get `dm_call_waiting { dmChannelId, endsAt }`, and a second one with
  `endsAt: null` when somebody is back. `ready` has the time as `waitingUntil`. When both are out the call ends at
  once.
- **Every call ends in `close_call`**: it takes the seats away, sends a leave for everybody still seated, then the
  end, and stores how the call ended in its message. Every other leave goes through `vacate`, whatever its cause.
- **Starting a call where there is one** joins it, so two people who press the button at once end up together.
  Somebody who is in it already gets `dm_call_in_progress`, on the socket that asked.
- A refused `dm_call_accept` has a code too: `dm_call_not_found`, `not_dm_member`, or `dm_call_in_progress` for the
  caller while it still rings.
- Starting another call or joining a voice channel ends a call the same person still rings.
- If the connection of the caller breaks while it rings, the call ends when it cannot come back any more (60 s).
- `ready` does not tell a member who declined a group call that it still rings.

**In the client** (`crates/call/src/session/direct.rs`):

- A client is in one call at a time. A direct call takes the place of a voice channel and the other way round.
- `dm_call_accepted` makes only the client that called enter. Whoever accepts enters with their click. A client
  that is in some other call stays there, also when another device of the account answered.
- A ring stops when the account itself answered, here or elsewhere (`answeredByUserId`). In a group somebody else
  answering does not stop it.
- An unanswered ring is never declined by the client: it goes after 60 s, so that the history says `missed`.
- After ending or declining a call, starting or accepting one in the same conversation waits until the server has
  worked through the end (a `ping` and its `pong`). Otherwise the end could hit the new call.
- After a new start the client does not enter an active call by itself. It could take the seat from another
  device of the account.
- The button with a camera turns the camera on once connected.

---

## Moderation

What others hear is `muted by themselves ∪ muted in the space ∪ no permission to speak`, and in the AFK channel
nothing.

| | Set by | Kept |
|---|---|---|
| Muted, deafened | the person, `voice_status`. Deafening mutes too, and undeafening ends both, as does unmuting while deafened | on the device, for the next call |
| Muted or deafened in the space | MUTE_MEMBERS, DEAFEN_MEMBERS: `voice_space_muted`, `voice_space_deafened` | `voice_restrictions` in the database |
| Not permitted | losing SPEAK: `voice_permission_muted` | nowhere; worked out from the roles whenever they change |
| Silenced, volume | the listener, for themselves. The server never hears of it | volume for good, silence until the call ends |

- While something is imposed the own button does nothing. What the person chose counts again afterwards.
- `voice_access_changed` works out the rights of everybody in the calls of a space again. Who may not be in a
  call any more leaves it.
- **Seats of bots.** A bot sits in several channels at once, and each seat is judged for itself. A mute with
  `channelId` is stored in `bot_seat_restrictions`, announced with `botSeat: true`, and counts again when the bot
  takes that seat again. `space_voice_state` and `ready` have it as `spaceVoiceStates["space:bot:channel"]`. The rows
  go with the channel, or when the bot leaves the space. `voice_disconnect` with `channelId` ends that seat only. Bots
  are not moved.
- **`voice_move`** needs MOVE_MEMBERS, in the same space, and the target must be able to connect there. The media
  connections start anew. Camera and share are off there, and an open game is closed.
- **`voice_disconnect`** needs DISCONNECT_MEMBERS.
- All of it needs a higher rank than the other person ([permissions.md](permissions.md)); otherwise the refusal is
  `role_hierarchy`.

### The AFK channel

A space can name a voice channel and a time (`afkChannelId`, `afkTimeoutSeconds`, set with MANAGE_SPACE).

- Nobody speaks there, not even the owner: SPEAK is denied to everyone. Soundboard and push to talk are off.
- The server does not listen to voices, so each client watches itself (`crates/ui/src/calls/away.rs`). Whoever has
  not spoken, muted, deafened or changed the channel for that long joins the AFK channel by the usual way. It is
  looked at every 10 s.
- Nobody is moved out of a direct call or the AFK channel, or if the channel does not exist or is no voice
  channel any more.

---

## The microphone

48 kHz in pieces of 10 ms, one channel, sent as Opus with high priority at the quality of the channel (64, 128 or
256 kbit/s; 48 in a direct call). Each packet also has the one before it (FEC), and lost ones are asked for (NACK).
Silence is sent like speech (no DTX): leaving it out clips the first syllable after a pause.

**When it opens.** When it is first needed: for somebody who joins muted, once they unmute. It then stays open until
the call ends, and is silent while muted, so that unmuting needs no device. After 2 s of silence the encoder stops.

| What happens | What follows |
|---|---|
| The chosen microphone is gone | the one of the system is used, the setting changes, a notice says so |
| There is none | listening only. The next one that is plugged in is used by itself |
| It is not allowed | listening only, with a button to try again. If the system does not ask any more, the notice opens its settings |
| Another one is plugged in during a call | a notice offers it |

**What is done to it**, in this order:

| Step | Computers, Android | Browsers | Usual |
|---|---|---|---|
| Echo | the processing of WebRTC (`crates/rtc/src/processing.rs`) | `echoCancellation` | on |
| Steady noise | the same, while "Voice alone" is off | `noiseSuppression`, while "Voice alone" is off | off |
| Loudness | the same | `autoGainControl` | on |
| Voice alone | DeepFilterNet3, 30 ms later; RNNoise, 10 ms later, where that is too slow | the same code, compiled to WebAssembly, on the audio thread | on |
| Volume | 0 to 200 %; a limiter above 100 % | same | 100 % |
| Gate | below | same | off |

The switch for noise suppression chooses between the two that work on noise, so never both do: on is "Voice alone", off is
what WebRTC and browsers have. It is in the settings and in the panel of a call, and makes a [sound](sounds.md).

**Voice alone** (`crates/voice`, `Cleaner`) has two filters:

- `Deep` runs DeepFilterNet3, a network that learned what voices are. `src/deep/` runs it itself, without a library for
  networks: those bring some forty crates and 20 MB, and need twice the time. Its weights are
  `model/deep-filter-net-3.bin` (4.3 MB), made by `scripts/voice-model.mjs` from the files of its authors. A test
  compares it with what the original program makes of the same sound.
- All of its steps are done for every piece. The original leaves some out while a voice is clear or missing. Its memories
  then miss a part, and it swallowed up to 11 dB of a voice for two seconds.
- Noise becomes 30 dB quieter, not silent: what is left hides mistakes. After 60 ms of digital silence it rests.
- `Isolation`, RNNoise, works for the first half second, until `Deep` knows the room, and wherever `Deep` is not there.
- **A slow device** goes back to RNNoise by itself, until the microphone is opened again: when all that is done to the
  voice takes more than 20 % of the time over 2 s. In a browser more would be too late for the next samples.
- **In a browser** the model is loaded with the first call (`/models/`), and the microphone does not wait for it. Its
  program needs vectors (SIMD), which every browser has since March 2023 (Safari 16.4).

Measured on a desktop processor with two synthetic voices of 14 s and made noise, at a distance of 0 to 15 dB. STOI says
how much is understood, 1 is all. The lowest and highest of the twelve mixtures without babble:

| | RNNoise | DeepFilterNet3 here |
|---|---|---|
| STOI with a fan, keys or hiss | 0.78 to 0.98 | 0.88 to 0.99 |
| Time for 10 ms, app | 0.05 ms | 0.35 ms |
| Time for 10 ms, WebAssembly (V8) | 0.06 ms | 0.33 ms |

People who talk in the background are voices too. They become quieter, but so does a voice that is hardly louder than
they are, by 1 to 6 dB.

**Gate.** Lets through only what is louder than a threshold, −100 to 0 dBFS (−50). It opens within 5 ms, stays open for
300 ms after the last loud moment and closes over 50 ms. The settings show the level and the threshold. While push to
talk is on the gate is off.

**Push to talk.** On as soon as a key for it is chosen. The microphone is open while the key is held, and closed when
the window loses it, for example because the computer locks. Which keys work outside of the window depends on the
system: see [clients.md](clients.md#keys-in-every-window). Where the app gets none, it hears only those pressed in its
window. While somebody writes, letters are letters.

**Who speaks.** Each client measures it itself, from what it plays. Whoever is over the level stays marked for 250 ms, so
that the ring does not flicker between words.

---

## What is heard

- Every voice and every share is played by itself and mixed here, so each has its own volume from 0 to 200 %. That of
  a person is kept on the device. That of a share, and its silence, last until the share ends.
- On top comes the output volume (0 to 200 %). A volume changes over 15 ms, so that nothing clicks. All is 3 dB
  louder than sent, with a limiter just below the maximum.
- **Attenuation** (off) makes shares quieter while somebody speaks, by 50 % unless chosen otherwise.
- **Speakers.** The chosen ones, or those of the system, also when it changes them. If the chosen ones are gone the
  system's are used, and the chosen ones again when they are back. They are opened when something is heard and closed
  1.5 s after it, so that a computer can sleep. On Windows the sound is not marked as a call: the system would make
  everything else quieter.
- **Clips** (cues, ringing, soundboard, the test tone) go the same way with a volume of their own: see
  [sounds.md](sounds.md) and [soundboard.md](soundboard.md).

| System | Devices |
|---|---|
| Windows | WASAPI, shared |
| macOS | Core Audio |
| Linux | the protocol of PulseAudio, which PipeWire speaks too. No library of the system is needed |
| Android | AAudio, as a call: see [mobile-native.md](mobile-native.md#calls) |
| Browsers | one `AudioContext`. The speakers can be chosen where the browser has `setSinkId` |

**Browsers let a page sound only after a touch.** The context is woken by the next touch or key. If the browser stops it
in a call it is tried again after 0.25, 1, 3, 10 and 30 s. A hum that nobody can hear keeps it alive.

---

## Pictures of others

A picture is asked for with the size it is drawn at (`watch`), starts paused, and flows once this client can play it
(`drawing`).

- **Voices** come by themselves. **Cameras** are shown by themselves; one can be closed for the rest of the call. **A
  share** is watched when somebody asks for it. One that has ended is not watched by itself the next time.
- The size is a step of 160, 320, 480, 640, 960, 1280, 1920, 2560 or 3840, up to 15 % enlarged. A share is asked for as
  if it were drawn twice as large, because of its text. More is asked for at once, less after 2 s.
- With the window hidden the smallest size is enough after 5 s.
- **Receive** (Settings > Voice): `normal`; `saver`, with the smallest cameras and shares as usual; `audio`, with no
  pictures at all but the sound of watched shares.
- The server measures what each connection carries and picks the size that fits, a share before cameras. It never goes
  below 400 kbit/s, so a voice and the smallest picture always go on. **The clock of the server has to run at the right
  speed**: a virtual machine whose clock is slow makes the network look as if it filled up, and pictures stay small.
- **A size stays** (`crates/media/src/call/steady.rs`). At the smallest delay mediasoup takes a connection to carry 85 %
  of what goes through, which is less than a share of 10 Mbit/s needs that is going through already: the share became
  small and large again within half a second, over and over, and flickered. So once a second the server says what the
  connection carries at least: 125 % of the most that went through as pictures in the last 30 reports, and never more
  than mediasoup itself measured.
- Two reports in a row with more than 10 % of the packets lost, or 150 ms later than usual, and it really is too narrow:
  the least is 400 kbit/s again, and shares stay at their smallest size for 10 s. The next time within 2 minutes it is
  20 s, then 40 and 80.

---

## What is sent, and how much

- **Only what somebody looks at.** The server says for each picture the largest size anybody wants (`wanted`). Larger
  sizes, or all of them, stop being encoded after 3 s, and start again at once.
- **The same track goes on.** Another device, another camera, another quality never makes a new connection. Only
  another codec, or a picture that gets another number of sizes, is sent anew over the same one.
- Pictures have low priority and the voice a high one, so pictures give way when there is not room for both. They start
  at 1 Mbit/s, so that text can be read at once.

| | Codec | Sizes |
|---|---|---|
| Camera | VP8, because every client encodes several sizes of it whatever its hardware can do | from 960 pixels on full, half and quarter; above 480 full and half; else one |
| Share | H.265 or H.264, or VP9 if chosen | H.265 and H.264 full and a lighter one; VP9 one |
| Sound of a share | Opus, stereo, 128 kbit/s | |

A call may use what mediasoup and both ends know: H.264 (High and Constrained Baseline), H.265 (Main), VP9, VP8, AV1 and
Opus (`crates/media/src/codecs.rs`). mediasoup knows H.265 only as we changed it ([0010](../decisions/0010-h265-for-shares.md)).

### Codec of a share

| Choice | What it means |
|---|---|
| Automatic | H.265 if the graphics card encodes it, otherwise H.264. Both leave the processor to the game that is shown |
| H.265 | the same as Automatic |
| H.264 | never H.265 |
| VP9 | sharper text at the same bitrate, encoded by the processor |

**Everybody sees the share.** A share begins as H.265 if this end encodes it in hardware and the instance knows it. As soon
as somebody watches who cannot play it, the media program says `unplayable` to whoever shares, and the share goes on in
H.264 for everybody, sent anew from the same capture. It stays like that until it ends; the next one begins as H.265
again.

High is taken if both ends have it: only hardware encoders offer it. H.264 does not guarantee hardware; the connection
inspector shows the encoder that really runs. If this end cannot encode VP9 or H.264 at all a share that needs it does not
start; for H.265 there is always H.264.

### Hardware

| System | Encodes H.264 | Decodes H.264 | H.265 | The rest |
|---|---|---|---|---|
| Windows | Media Foundation, on the card that captures | the same | both, if the card has it | libwebrtc, on the processor |
| macOS | VideoToolbox | VideoToolbox | what libwebrtc says it can do there | libwebrtc |
| Linux | VA-API | libwebrtc, on the processor | neither | libwebrtc |
| Android | MediaCodec, the chip before software | MediaCodec, VP9 too | both, only on the chip | libwebrtc |
| Browsers | what the browser does | same | same | same |

Through Media Foundation the encoder is that of the card's own driver: AMF of AMD, NVENC of NVIDIA, Quick Sync of Intel.

What H.265 is worth, on Windows with an RX 6700 XT, the same moving pictures in 1080p at 60 a second
(`how_good` in `crates/video/tests/codecs.rs`, release build; no other card was measured):

| | 3 Mbit/s | 6 Mbit/s | 10 Mbit/s | A picture takes |
|---|---|---|---|---|
| H.264 High | 34.7 dB | 39.1 dB | 42.1 dB | 7.9 ms |
| H.265 Main | 36.2 dB | 40.7 dB | 44.9 dB | 6.0 ms |

**How many bits a picture may take** is counted beside the encoder (`crates/video/src/steady.rs`), not by the bitrate that
WebRTC tells. What a screen saved while it stood still is there for the first pictures that move, up to a tenth of a
second of it. If a picture took too much the next ones are asked to be smaller, and if more than a quarter of a second of
bits is missing one is left out. More than a second of it is forgotten, or a
connection that suddenly carries a tenth would stop the share for ten seconds. Encoders that are kept in hand like this say so (`holds_rate`), and WebRTC leaves out no
picture of them. The encoder of Windows is also told how much it may be wrong at once: AMD's driver made single pictures
many times too large otherwise.

Without it WebRTC left out pictures as soon as a screen began to move, each of which made the rate it told lower, so that
the next picture was larger still. Who watched saw a few pictures a second. Measured with `crates/rtc/tests/moving.rs`
(release build, RX 6700 XT, 1080p at 60, a page that stands still for 3 s and is scrolled for 6, four times):

| Upload, codec | | Pictures in a second of movement | Longest without one | Ended at |
|---|---|---|---|---|
| 12 Mbit/s, H.265 | 1.19.0-beta-6 | 0 to 38 | 6 s | 540p |
| | now | 60, in the first second 49 to 55 | 0.21 s | 1080p |
| 12 Mbit/s, H.264 | 1.19.0-beta-6 | 1 to 74 | 1.1 s | 1080p, 540p between |
| | now | 60, in the first second 55 | 0.16 s | 1080p |
| 6 Mbit/s, H.265 | 1.19.0-beta-6 | 0 to 32 | 3.6 s | 540p |
| | now | 60, in the first second 17 to 56 | 0.23 s | 1080p |
| 6 Mbit/s, H.264 | 1.19.0-beta-6 | 1 to 36 | 0.9 s | 360p |
| | now | 60, in the first second 56 | 0.14 s | 1080p |

Beside a build that keeps every processor busy it stays at 60. Three films in 4K that fill the video part of the card leave
20 to 30, and nothing stands still for more than a quarter of a second. Higher priorities for the card than the one that
is set did not change that.

To measure it, the server runs on another system (WSL) whose network is made narrow with `tc`: what arrives by UDP goes
through `ifb0` with `tbf rate 12mbit burst 10kb latency 200ms` and `netem delay 10ms` behind it. Compare the clocks of both
systems first. One that ran 8 % slow made every result wrong, as WebRTC took it for a network that gets slower.

If a hardware encoder does not start, another one is used. The libraries of VA-API are loaded when they are needed, so
the app runs without them.

### Less, when something is short

What the person chose is never rewritten. Each rule lowers what is sent, and lets go again.

| Rule | When | What |
|---|---|---|
| `governor.rs` | a share is too much three times in 6 s, or far too much twice in 4 s, see below | it goes down a step. After 60 s one step up; the wait doubles up to 15 min if that was too much |
| `effort.rs` | a phone is warm or saves its battery | at most 20 pictures a second |
| | a phone is hot | at most 12, at half the size |
| `uplink.rs` | a game is open | see below |
| WebRTC itself | the network is short | text keeps its size and gets fewer pictures; a game or a camera gives up both |

Sound is never touched.

#### The steps of a share

| Chosen | Steps |
|---|---|
| Nothing | 1080p at 60, 720p at 60, 720p at 30, 540p at 30, 540p at 20 |
| Only a rate | the same, never faster than that |
| A size, or text | that size at the chosen rate, at 30, at 20 |

Sizes the instance does not allow are left out. With a bitrate that is known to be less than 60 % of the usual one of a
size, by choice or by the limits of the instance, the share begins further down.

It is too much (`strain.rs`) if

- the encoder says that the processor is short;
- fewer than 70 % of the pictures there are come through the encoder. WebRTC leaves some out when something cannot keep
  up, and does not say so;
- a picture takes longer to encode than one and a half times the pause to the next, or three quarters of it while a game
  runs on this computer ([activity-presence.md](activity-presence.md)). A video chip gets that slow when something else
  fills the card;
- without a chosen size: the upload is estimated at less than 60 % of what is usual for the step, and the pictures take at
  least 70 % of it. Then a smaller picture looks better. It goes up again only if the estimate is enough for that step.

It is far too much if fewer than 40 % of the pictures come through, or one takes as long as three: who watches sees it
stand still.

All of it comes from the numbers the call reads anyway once a second, and is looked at every 2 s. Nothing is measured for it.

A game alone is no reason to send less. Beside one that fills the card (RX 6700 XT, H.265, four runs) a share in 1080p
at 60 took 2 to 3 % of the game's pictures a second. Smaller ones took between nothing and 4 %, which is as much as the runs
differ: so little is gained that the picture stays until the chip is really late.

#### A share beside a game

A share takes all the upload there is, and every packet of a game then waits in the router behind it. So while a
real-time game is connected ([games-platform.md](games-platform.md#real-time)) the client looks once a second at what it
sends:

- Three times in a row at 85 % of the estimated upload, and the share is limited to 60 % of that, at least 300 kbit/s. If
  it still fills the upload the limit goes down again, to 80 % of itself or less.
- While there is room the limit goes up by half. After a raise that was too much it waits longer before the next one, up
  to 128 s.
- The limit is gone when the game closes. A share that does not fill the upload is left alone.

---

## Sharing a screen

### From choosing to sending

1. **Choose.** The app lists screens and windows with small pictures and already shows what was shared last time, or the
   only screen there is. On Wayland and Android the system asks instead, and in browsers the browser.
2. **Look.** What was chosen is captured and shown to the person alone. The quality can be changed meanwhile.
3. **Start.** Only now it is sent, and `voice_status` tells the others.

On phones choosing and starting are one step, because there is nothing to look at beside the app. Closing the window
before the start ends the capture. A share ends with its button or key, with the bar of the system or browser, when the
shared window closes, when the permission goes and with the call; each way ends picture and sound together.

A shared window that somebody closes, and a question of the system that somebody declines, are no errors and say nothing.

| System | Captures with | |
|---|---|---|
| Windows | Windows Graphics Capture | stays on the graphics card. The border around it is switched off where Windows allows it |
| macOS 12.3 and later | ScreenCaptureKit | needs the permission of the system, which counts from the next start of the app |
| Linux, X11 | shared memory of the X server | |
| Linux, Wayland | the ScreenCast portal and PipeWire | the desktop asks what to share |
| Android | MediaProjection | asks every time |
| Browsers | `getDisplayMedia` | browsers of phones cannot |

A picture that does not change is repeated at the full rate for half a second, so that it gets sharp, and then once a
second. That begins one and a half pauses after the last one, so that no picture is repeated right before a new one. On
Windows a picture that comes before its time waits until then, or until a newer one takes its place. So a share has exactly
as many pictures as it should: before, one of 60 had up to 81 from a screen of 165 Hz.

### Quality

| Setting | Choices | Usual |
|---|---|---|
| Size | automatic, 540, 720, 1080, 1440, 2160, or that of the screen | automatic |
| Pictures a second | automatic, 30, 45, 60, 75, 90, 120 | automatic |
| What for | gaming, which keeps the movement, or text, which keeps the size | gaming |
| Codec | automatic, H.265, H.264, VP9 | automatic |
| Bitrate | automatic, or a number if the instance allows it | automatic |
| System audio | | off |
| Force SDR | Windows only, see below | off |

Nobody has to choose any of them. Size, rate and sound are shown at once, and the rest under "advanced settings"; one
press sets everything that is about quality back to automatic. What was chosen up to 1.19.0-beta-5, where a size and a rate
always had to be, is forgotten once, except the sound and Force SDR.

They can be changed while something is shared, except Force SDR. Only another codec, or another number of sizes, sends
the share anew, from the same capture and without a question. For those who watch it is away for a moment and stays the
same share.

The automatic bitrate in kbit/s, for 30, 45, 60, 75, 90 and 120 pictures a second (`crates/call/src/quality/screen.rs`):

| Lines | VP9 and H.265 | H.264 |
|---|---|---|
| 540 | 1500, 2000, 2500, 2800, 3200, 4000 | 2000, 2500, 3000, 3500, 4000, 5000 |
| 720 | 3000, 3500, 4000, 4500, 5000, 6000 | 3500, 4500, 5000, 5500, 6500, 7500 |
| 1080 | 6000, 7000, 8000, 9000, 10000, 12000 | 7500, 9000, 10000, 11500, 12500, 15000 |
| 1440 | 10000, 12000, 14000, 16000, 18000, 22000 | 12500, 15000, 18000, 20000, 22500, 27500 |
| 2160 | 20000, 24000, 28000, 32000, 38000, 45000 | 25000, 30000, 35000, 40000, 47500, 56000 |

The size of the screen gets the number of the nearest line, scaled by its pixels and its rate.

**The lighter copy.** With H.264 and H.265 a share also goes out smaller, for whoever draws it small or has a slow connection: half
the size or less, down to 540 lines, at most 30 pictures a second, 300 to 1500 kbit/s and never more than a quarter of the
large one. Nobody wants it, nobody encodes it.

### Limits of the instance

Set by its admins ([admin.md](admin.md)): the sizes and rates to choose from, the highest of both, the lowest and highest
bitrate, whether a bitrate of one's own is allowed, and other numbers for single places of the table above. Cameras have
limits of their own (720p, 30 and 2 Mbit/s if nothing is set); in the mode `fixed` nobody chooses.

- What somebody chose is fitted to the limits whenever it is used: the nearest size and rate that are allowed, the bitrate
  within the range. The choice itself stays, so a strict server does not lower the next share elsewhere.
- **Only clients keep to them.** The media program passes on what it gets, whatever its bitrate, size or rate. A changed
  client can go beyond.

### Sound of the computer

It is everything the computer plays, without the app and all programs it started. So nobody hears their own voice back.
Where the system cannot leave the app out nothing is shared, and a notice says so.

| System | How | Needs |
|---|---|---|
| Windows | loopback of a process, with the app left out | Windows 10 of 2020 or later |
| macOS | a tap of Core Audio | 14.4; the system asks for the permission |
| Linux | records every other program and adds them up | PulseAudio, or PipeWire with its protocol |
| Android | not possible | |
| Browsers | what `getDisplayMedia` gives, asked with `restrictOwnAudio` | depends on browser and system; the settings say so |

- It can be switched on and off while something is shared; the picture goes on. In browsers it can be switched on later
  only if it was granted when the share began.
- Films, songs and games inside of Veyvox are left out too. Whoever wants others to hear them plays them in another
  program.
- A program that routes the sound of others plays it a second time in its own name, and then nobody can leave it out. Such
  a program has to leave Veyvox alone.

### HDR

A screen in HDR has colours brighter than the white of a page. Sent as they are, everything looks grey and dull
elsewhere. **Force SDR** brings them into the usual range before they are sent. It exists on Windows; macOS does it by
itself.

The capture then keeps the full range (`crates/video/src/system/windows/`). `peak.rs` finds the brightest colour of each
picture, and `tone.rs` lets Direct2D map it, with the brightness that Windows is set to for white. The screen itself is
never changed. The choice counts from the start of a capture, so it cannot change while something is shared.

### Shares of others

`voice_status` and the tracks say together whether somebody shares:

| What is seen | The share |
|---|---|
| the track is there | is live |
| it is gone, and they said that they stopped, or they left | is over at once |
| it is gone and nothing was said, as when it is sent anew | is over after 2 s |
| this client connected anew | gets 10 s to appear: everybody comes back in their own time |

Until it is over, watching it, its volume and its silence stay as they are.

**Who watches** is told by the server to the sharer (`watched`), so no client has to announce it. Somebody appears at once
and goes after 2 s. The own tile shows how many, and who when asked.

---

## The camera

- 720p at 30 pictures a second unless chosen otherwise, within the limits of the instance.
- **Preview** in the settings and before joining: seen by oneself only. Turning the camera on in the call sends the same
  capture.
- **Switching** opens the other one first. If that fails the old one stays, the setting goes back, and a notice says so.
- If the chosen one is gone the usual one is taken. If it disappears while it is on, it is off, with a notice.
- The mode of the camera is the one with the least work that gives the wanted size and rate.
- On phones it is off while nobody sees the app, and is offered again afterwards.

| System | Cameras |
|---|---|
| Windows | Media Foundation |
| macOS | AVFoundation |
| Linux | Video4Linux |
| Android | Camera2, front and back |
| Browsers | `getUserMedia`; on phones by the side they look at |

---

## What is seen of a call

`crates/ui/src/calls/`, `stage/` the tiles and `pocket.rs` in it those of phones.

- **Tiles.** Everybody has one. Whoever shares with the camera on has two; a game that is played there has one too. They can
  be dragged into another order.
- **Layouts**, kept on the device: a grid, or a stage with one large tile and the others in a strip below it or on its right. Large is
  a shared screen, else a camera, else anybody, others before oneself; more can be put there by hand. Whoever is looked at with a
  click leaves the strip where it is.
- **The bar** below has what one does in the call. How it looks (layout, own view, full screen) and the chat are in the header. A dot on
  that button says that something is hidden.
- **The own view** can be hidden, camera and share each for themselves, and also people without a picture.
- **Full screen** with a double click or its button. Bar and names go after 2.5 s without movement.
- **A floating window** shows the call while something else is open. It keeps to the sides of the window and can be
  switched off.
- On phones a share fills the call by itself until somebody chooses something else.
- **A line on a watched share** says why it is not well, after 3 s, and goes 5 s after it is: this client reconnects, the
  computer of the sharer is too slow, their network, or the own one.
- **The menu of a person** has the volume, silence, closing their camera here, and what moderation allows.
- The system shows that a call is going on where it has a place for it.

### Statistics

The connection inspector shows round trip, loss and jitter, and for each stream the codec, the encoder or decoder, whether
that is hardware, size, rate and bitrate, once a second.

| | Good up to | Fair up to |
|---|---|---|
| Round trip | 80 ms | 200 ms |
| Loss | 1 % | 5 % |
| Jitter | 30 ms | 80 ms |

The bars beside the call are looked at every 5 s: excellent up to 120 ms and 1 % loss, good up to 250 ms and 4 %, else poor.

A recording takes one sample a second for up to an hour and ends with the call. It is copied as JSON
(`veyvox-stream-diagnostics`, version 1) and has no names, ids or addresses in it.

---

## Settings

Kept for each account on the device, not on the server.

| Setting | Usual |
|---|---|
| Microphone, speakers, camera | those of the system |
| Input and output volume | 100 % |
| Echo cancellation, automatic gain, noise suppression | on |
| Gate | off, −50 dBFS |
| Attenuation | off, 50 % |
| Receive | normal |
| Asking before a join | off, 250 ms |
| Volume of cues | 100 % ([sounds.md](sounds.md)) |
| Floating window | on |

What the app before 1.19 had is taken over once (`crates/ui/src/adoption/`).

---

## Tests

| Where | What |
|---|---|
| `crates/call/src/{session,media,negotiation}/tests.rs` | the rules, with a server and an engine that are only messages |
| `crates/rtc/tests/`, `crates/call-host/tests/` | libwebrtc, and the program as the app starts it |
| `crates/video/tests/`, `crates/audio/tests/` | encoders, screens and devices of the computer they run on |
| `crates/media/tests/` | the media program; `recovery.rs` ends its workers |
| `benchmarks/calls/` | calls between real browsers: what they cost, and how they do on a bad network |
