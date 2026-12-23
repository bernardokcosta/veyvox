# System Sounds

Single source of truth for the in-app audio cue layer. Files live in
`packages/web/public/sounds/` as **Ogg Vorbis** (`.ogg`). Most cues are wired
to exactly one event; the two `stream_user_*` cues are dual-audience (see
their rows). Ordinary cues are self-authored (no third-party/Discord audio).
The Juno memory clip is separately user-supplied; no authorship/license claim
is inferred (source/output hashes in `public/games/juno/manifest.json`). Juno's
16 user-supplied neon effects live in `public/sounds/juno/`, with unchanged
Ogg bytes/hashes and the supplied provenance statement in its `manifest.json`.

Source files:
- Controller: `packages/web/src/components/voice/SoundController.tsx`
- Viewer-action cues: `packages/web/src/components/voice/StreamTile.tsx`
  (`handleViewerWatchToggle`)
- Audio engine: `packages/web/src/audio/AudioManager.ts`
- Alert gate (Do Not Disturb): `packages/web/src/utils/alerts.ts`
  (`playAlertSound`, `showAlertNotification`), pure rule `isAlertAllowed` in
  `packages/shared/src/messageAlerts.ts`; OS notifications raised by
  `packages/web/src/components/NotificationController.tsx`, and by the server for a
  closed browser ([push.md](push.md))
- What the user is looking at (window focus, channels on screen):
  `packages/web/src/utils/windowAttention.ts`
- Pure helpers: `packages/shared/src/messageAlerts.ts` (also the server's rule),
  `packages/web/src/utils/streamWatchProtocol.ts`,
  `packages/web/src/utils/voiceSoundTransitions.ts` (mute/deafen cue selection)
- SFX volume: `packages/web/src/utils/sfx.ts` (`getSfxVolume`, `SFX_BASE_VOLUME`)
- Settings: `packages/web/src/stores/voiceStore.ts`
  (`soundEffectVolume`, `messageSoundAllChannels`),
  `packages/web/src/components/modals/settingsPanels/VoicePanel.tsx`
- Per-space and per-channel notification settings:
  `packages/web/src/stores/notificationSettingsStore.ts`,
  `packages/web/src/hooks/useNotificationSettings.ts`,
  `packages/web/src/components/notifications/`, server
  `packages/server/src/routes/notificationSettings.ts`, shared rule
  `resolveChannelNotificationPolicy` in `packages/shared/src/types.ts`

---

## Inventory & Trigger Map

User-uploaded space clips are separate from system cues: see
[soundboard.md](soundboard.md). They share AudioManager's output bus/device and
limiter, but have an independent panel volume and voice-scoped lifecycle.

System cues (including ringing loops and output test tones), Juno effects and
music hold the audio context during startup and playback. Playback owners
release on end, cancellation or failure; the 1.5-second idle suspend does not
cut off a playing source. An unrelated gesture only retries a resume if audio
is already requested.

| File | Event | Audience | Trigger |
|---|---|---|---|
| `mute.ogg` | "I am now muted" (any cause) | self | `effectiveMuted` flips true while LK-connected. Effective = self toggle ∪ space-mute ∪ permission-mute. Suppressed when the deafen state also flipped this tick (see Mute/deafen cue selection). |
| `unmute.ogg` | "I am no longer muted" | self | `effectiveMuted` flips false while LK-connected. Suppressed when the deafen state also flipped this tick. |
| `deafen.ogg` | "I am now deafened" | self | `effectiveDeafened` flips true while LK-connected. Takes priority over the coincident mute cue. |
| `undeafen.ogg` | "I am no longer deafened" | self | `effectiveDeafened` flips false while LK-connected. Takes priority over the coincident unmute cue. |
| `camera_on.ogg` | self camera enabled | self | `voiceStore.isCameraOn` flips true. |
| `camera_off.ogg` | self camera disabled | self | `voiceStore.isCameraOn` flips false. |
| `user_join.ogg` | someone (incl. self) joined the voice channel | everyone in call | self `isLiveKitConnected` flips true OR a remote participant appears in `participants[]`. |
| `user_leave.ogg` | a remote participant left voice | everyone in call (excl. the leaver) | a userId disappears from `participants[]`. Suppressed for self (uses `disconnect.ogg`) and during teardown (`justDisconnected` guard). |
| `disconnect.ogg` | self left voice | self | `isLiveKitConnected` flips false. |
| `call_ringing.ogg` | incoming DM call (loop) | callee | `voiceStore.incomingCall !== null`. Loops while ringing; cleaned up on accept/reject/timeout. Alert: withheld on Do Not Disturb (see below). |
| `call_calling.ogg` | outgoing DM call (loop) | caller | `voiceStore.outgoingCall !== null`. |
| `stream_started.ogg` | any participant started a screen share | everyone in call (incl. the streamer) | a userId appears in the `participants[].isScreenSharing` set. |
| `stream_ended.ogg` | any participant stopped a screen share | everyone in call | a userId leaves the `participants[].isScreenSharing` set. |
| `stream_user_joined.ogg` | (a) a viewer started watching **my** stream; (b) **I** started watching someone's stream | streamer **and** the acting viewer | (a) streamer-side: `streamWatchers[own LiveKit identity]` gains a watcher identity. (b) viewer-side: local feedback played by `handleViewerWatchToggle(_, true)` on the explicit "Watch Stream" action. |
| `stream_user_left.ogg` | (a) a viewer stopped watching **my** stream; (b) **I** stopped watching someone's stream | streamer **and** the acting viewer | (a) streamer-side: `streamWatchers[own LiveKit identity]` loses a watcher identity (suppressed for the whole set when self-stream-end fires — see Mechanism Notes). (b) viewer-side: local feedback played by `handleViewerWatchToggle(_, false)` on the explicit "Stop Watching" action. |
| `message.ogg` | new chat message arrived | self | The message is a `message` alert (see "Which messages alert" below). User can flip `messageSoundAllChannels` to fire on every channel. Alert: withheld on Do Not Disturb (see below). |
| `juno_memory.ogg` | confirmed rare memory-card play | supported clients following the voice table, including spectators | `JunoSession` owns one `JunoSounds`; a new confirmed memory `lastMove.id` plays the user-supplied 2.79s clip through AudioManager/SFX output only. |
| `juno_intoxicated.ogg` | confirmed rare Entorpecido play | supported table followers, including spectators | Same session owner/bus/dubbing and confirmed-id guards; complete user-supplied 2.294542s stereo 24kHz clip, Vorbis-encoded without normalization/content edits. |
| `juno_pizza.ogg` | confirmed Pizza Maluca activation | supported table followers, including spectators | Same owner/bus/pt-BR edition; complete user-supplied 2.205292s stereo 24kHz clip, Vorbis-encoded without trimming, normalization or content edits. |
| `juno_monarch.ogg` | confirmed Monarca hand-swap play | supported table followers, including spectators | Same owner/bus/pt-BR edition; complete user-supplied 1.835542s stereo 24kHz clip, Vorbis-encoded without trimming, normalization or content edits. |
| `juno_zika.ogg` | confirmed Zika special-card purge play | supported table followers, including spectators | Same owner/bus/pt-BR edition; complete user-supplied 2.415042s stereo 24kHz clip, Vorbis-encoded without trimming, normalization or content edits. |
| `juno_galinhauves.ogg` | confirmed Galinhauves egg-drop play | supported table followers, including spectators | Same owner/bus/pt-BR edition; complete user-supplied 3.275917s stereo 24kHz clip, Vorbis-encoded without trimming, normalization or content edits. |

The six supplied rare-card cues are not message/notification alerts and are never published to
LiveKit or microphone capture. It obeys existing SFX volume, self deafen and
space deafen for the host-issued identity (microphone mute does not suppress
local playback). Seen ids are consumed even while silent. Mount/initial read,
same-id polling and reconnect do not replay history; state with less than 42s
remaining of a 45s turn is considered stale for audio. Loads older than three
seconds are stopped on completion. Pending and playing cues are canceled on
scope/account/room exit, disconnection, deafen or zero SFX volume. Audio/autoplay
failure never rejects a game update. Browser validation proves decode/output
playback, not the clip's spoken content or a live multi-device voice session.

### Juno neon effects

`components/games/junoSoundCues.ts` is the typed inventory/transition selector;
the session's `JunoSounds` owns all short cues, including original memory dubbing.
Every file below is under `public/sounds/juno/`, unchanged from the supplied pack:

| File | Confirmed event / audience |
|---|---|
| `carta_jogada.ogg` | Ordinary numbered-card play; all followers |
| `carta_comprada.ogg` | Positive-amount draw/timeout; all followers; memory miss for other followers |
| `mais_dois.ogg`, `mais_quatro.ogg` | +2 / +4 play, replacing ordinary play |
| `inverter.ogg`, `bloquear.ogg`, `coringa.ogg` | Reverse / skip / wild play, replacing ordinary play |
| `embaralhar.ogg` | New confirmed round start, including after a rematch lobby |
| `uno.ogg` | Confirmed announce or newly announced play; prior explicit announcement is not repeated |
| `denuncia_martelo.ogg` | Confirmed positive-amount report; all followers |
| `seu_turno.ogg` | Transition to the local seated player's turn, including first turn |
| `vitoria.ogg`, `derrota.ogg` | Live playing→finished transition with a winner, for seated players only |
| `jogada_invalida.ogg` | New `juno_invalid_move` refusal or own confirmed memory/intoxicated miss, local only |
| `botao.ogg`, `selecionar_carta.ogg` | Enabled button/summary click or hand-card selection, local only |

The table's capture handler also covers keyboard-generated clicks and its React
portal controls. Disabled controls, hovering, focus and slider movement do not
make click sounds. A transient callback in the existing Juno store reaches only
the current session owner; no local feedback is sent to the server.

Gain multiplies `getSfxVolume() * effectsPercent/100` by pack gain 0.65 for ordinary
cues, 0.70 for specials/announcement/report/victory, and 0.35 for UI/invalid cues.
Memory keeps its existing gain 1. Separate envelope and volume gains provide
10ms fades and live slider changes without restarting any source. Five bounded
lanes (move, announcement, turn, result, interface) replace older same-lane work,
including pending loads. Results supersede all prior audio and do not stack a
final-card sound. Spectators get game actions but never victory/defeat/turn cues.

Initial views, different rounds, polls and reconnect are silent; stale/private
state loss stops audio and rebaselines. Turn-resetting moves use the existing
42s-remaining freshness check, including every memory miss and a draw whose actor
is no longer the current player (an unplayable/empty draw advances the turn).
Announce/report and playable draws retain the deadline, so new confirmed ids are
their trigger even late in a turn; the wire contract has no independent move
timestamp. All loads still expire after 3s.

Entorpecido uses the same gain 1/real pt-BR edition as memory. An ordinary
`intoxicated_miss` reuses local invalid feedback for its actor and draw feedback
for other followers, respecting actual draw amount; it resets the turn and uses
the same freshness cutoff. A wrong-color wild remains the ordinary wild cue,
without an additional penalty sound. Initial reads/polls/reconnect/silence never
replay the 2.29s clip. No new audio bus, dependency or voice publication.
Every lane and pending load obeys local/global SFX zero, self/space deafen,
account/origin/channel identity, voice disconnection and owner cleanup. Failures
never reject gameplay. Music and microphone/publication routing are unchanged.

Pizza uses the same gain 1 and actual pt-BR edition. Its cue requires a new
confirmed active-resolution move no more than three seconds old. It never replays
on initial mount, polling or reopening, even while the pause is active. The
next-player cue is deferred until the server clears resolution, without repeating
the pizza cue on that same move ID. Last-card victory keeps result-only audio.
All existing lane limits, output/volume/deafen and scope/load cleanup apply.

### Juno personal audio and focused music

Juno's personal effects/music controls live in its gear modal and default to
100%, stored only in `backspace-juno-preferences`. The effects percentage
multiplies `getSfxVolume()` through a Juno-owned gain on cached short buffers;
current sources change gain live without replay. Zero/deafen cancels pending
loads too. The existing memory move-id, freshness, initial-read and reconnect
suppression rules above remain unchanged. Dubbing and special-card artwork share
the real `JUNO_DUBBINGS` catalog: Automatic (the default) currently resolves to
the only supplied pt-BR edition for any UI language; explicit pt-BR also works.

The separate unchanged `public/games/juno/music/charting-the-dark.mp3` is the
user-supplied approximately 181.52s background track, not a new system cue. Its
4,363,065 bytes/SHA-256/source provenance live in `games/juno/manifest.json`;
no authorship/license claim or offline availability is inferred. A managed
HTMLAudioElement streams it to `ensureContext()` → local GainNode → existing
`getMasterOutput()`/limiter/device. It does not allocate a second AudioContext or
cache roughly 64MB of decoded music PCM. The music is first loaded only when
Juno is eligible, loops locally and is never captured/published into LiveKit.

The 100% control represents gain `0.20` before global output-volume scaling and
the existing master boost/limiter. Formula: `0.20 * music/100 * output/100`.
It is independent of the global SFX slider, respects self/space deafen and global
output zero, and ignores ordinary microphone mute. Preferences never write
global volume/device settings. Music pauses outside the main focused Juno view,
including hidden tabs, window blur/minimize and actual mobile transition/overlay
state. Settings/rules/ranking within the game keep it eligible. Music
also pauses for the soundboard, screen-share setup and incoming-call overlays,
whose existing state lives outside `activeModal`. The same target
resumes from its in-memory position; scope exit removes media source/gain and
aborts the element load. Generation checks and zero gain prevent stale starts.
Autoplay/setup failure is contained and exposes a gesture retry in game settings;
no game mutation, forced autoplay or repeated alert. Headless validation verifies
real HTTP 503 → 200 recovery through the retry control: a media error requires
`load()` to reselect the resource on the same routed element, with generation
invalidation and zero gain retained. Headless validation also measures
real streamed MP3 playback/nonzero PCM/gains and navigation pause/resume; OS
window focus/hidden policy is also covered by controlled event/unit tests, not
claimed as installed-app or real multi-device media acceptance.

---

## Which messages alert

One predicate decides whether a newly arrived message alerts the user:
`messageAlertsUser(event, { everyMessage })` in `utils/alerts.ts`, over the pure
rule `isMessageAlert` in `packages/shared/src/messageAlerts.ts`. `SoundController`
calls it before `message.ogg` and `NotificationController` calls it before the
new-message OS notification, so the two outputs cannot drift apart. One
difference: the line a call writes into its DM while it rings raises no
notification, because the ring has its own. The text comes from
`utils/notificationBody.ts`: mentions by name, system messages as the app shows
them, no Markdown. The Android app shows both kinds through its shell
(mobile-native.md, "Notifications").

**Rule.** Never for the user's own message. Never for a message in a channel
the user is looking at (below). Otherwise always for a DM. For a
space channel it follows the channel's notification policy (below): never
while the channel or its space is muted, never on `nothing` (mentions
included), always on `all`, and on `mentions` (the default) only for a message
that mentions the user (`messageMentions`): a `<@id>` token for them, a
`@everyone` / `@here` unless the space's `suppressEveryone` is on, or a role
they hold unless `suppressRoles` is on. The switches never hold back a direct
mention, and they do not change `all`, `nothing`, a mute, the every-message
sound or DMs.

| Channel policy | Plain message | Mentions the user | `@everyone` / `@here` | Role the user holds | `messageSoundAllChannels` on (sound only) |
|---|---|---|---|---|---|
| `all` | alerts | alerts | alerts | alerts | alerts |
| `mentions` (default) | no | alerts | alerts unless `suppressEveryone` | alerts unless `suppressRoles` | alerts |
| `nothing` | no | no | no | no | no |
| muted (any level) | no | no | no | no | no |
| DM (any setting) | alerts | alerts | alerts | alerts | alerts |
| channel in view (DM or space, any setting) | no | no | no | no | no |

**A channel the user is looking at never alerts.** `isChannelInView`
(`utils/windowAttention.ts`) holds when a `MessageList` for the channel is
mounted and the window has the user's attention; `messageAlertsUser` checks
it before the pure rule `isMessageAlert`, which stays about the message and
the channel's settings. They see the message arrive, so no
`message.ogg` and no OS notification, for a DM too, on `all`, for a mention,
and with the every-message preference on. Neither the scroll position nor
the new-messages pill matters: an open channel read further up still counts
as seen.
- *On screen.* Each mounted `MessageList` declares its channel
  (`showChannelOnScreen`, reference counted, withdrawn on unmount): the main
  view, the text chat beside a voice channel, the mobile chat screen. It does
  not use `currentChannelId`, which can stay set after the view is gone. On
  mobile, a screen pushed above the chat (members, profile) leaves the chat
  mounted underneath, so its channel still counts as on screen.
- *Attention.* The window is visible and focused. `trackWindowAttention`
  follows `focus`/`blur`/`visibilitychange` and, on desktop, the bridge's
  `onWindowFocusChange`; `NotificationController` and `SoundController` each
  run it while mounted. Without a tracker, `hasWindowAttention` asks the
  document. `NotificationController` already raised no notification at all
  while the window has the user's attention; it reads the same flag.
- *Out of view.* Any other channel, or the same one once the window loses
  focus or is hidden, alerts as the rest of this section says.

**Mass mentions come from the stamp.** `@everyone`, `@here` and roles are read
from the message's `mentionEveryone` and `mentionRoleIds`, which the instance
hosting the space sets only for what it let through: anything from an author
with MENTION_EVERYONE, and mentions of roles marked mentionable from anyone
(permissions.md, "Mass mentions"), never from the text. A space on an
instance from before the permission sends no stamp, so its `@everyone` does
not alert. Direct `<@id>` mentions are read from the text, as before. The
user's roles are their roles on the space's instance (`myRoleIds` on the
space, from `ready` and from each `GET /api/spaces/:id`, kept for spaces that
are not open, read by `selectMyRoleIdsInChannel`). The owner group mention
(`<@&owner>`, stamped as the role id `owner`) counts as a role the space's
owner holds (`selectOwnsChannelSpace`), so it follows the role column and
`suppressRoles`. The message highlight in
`Message.tsx` uses the same `messageMentions` and shows any of the three,
whatever the switches say.

**Whose message, whose mention.** Compare the message author and `<@id>` token
against the current native account ID. Exact retained usernames are display
data, not an alternate identity or origin. Own messages never alert as another
account, and unknown-session events cannot name the current user.

**The every-message preference.** `messageSoundAllChannels` ("Play sound for
every message") widens the sound only. `SoundController` passes it as
`everyMessage`; `NotificationController` does not, so OS notifications follow
the channel policy whatever the preference says. It widens a channel on
`mentions` only: a channel the user set to `nothing`, or muted, stays silent,
because that choice is about the one channel and the preference is a general
one.

**Pokes never alert.** A poke (websocket.md, "Channel pokes") reaches the
client as a `channel_poke` event, not a `message_created`, and
`chatStore.addRealtimeMessage` keeps channel system rows out of
`realtimeMessageEvents`, so the predicate never sees one: no `message.ogg`,
no OS notification and no unread dot, on any notification level. A poke has
no sound of its own; its only cue is the avatar animation in the open
channel, which follows the same gates as an alert would (not in DND, not in
a muted channel or one set to `nothing`, unless the viewer is the poker) and
also skips reduced motion.

**Order.** The predicate decides first, then Do Not Disturb (below) withholds
what it allowed. A batch of events raises at most one sound and at most one
notification, for the first message that alerts.

**Desktop clicks.** The main process keeps each native notification
referenced until it is clicked or closed, so Windows does not drop its click
(desktop.md, "Notifications").

---

## Notification settings

Per-space and per-channel settings decide which space messages alert. DMs are
not governed by them.

**Values.** A level, `all` | `mentions` | `nothing`, and a mute: off, or on
until a time (1 h, 8 h, 24 h from when it was set, server clock) or until
lifted. A space's level defaults to `mentions`; a channel's level is "not
chosen" until set, and then it inherits its space's. A channel is muted while
its own mute or its space's is in force. `resolveChannelNotificationPolicy`
in `@veyvox/shared` holds the inheritance and mute rules in one place.
The space setting also has two switches, `suppressEveryone` and
`suppressRoles` (off by default). They are space-wide only: a channel inherits
them and cannot set them, so a channel's level never undoes them.

**Where they live.** On the selected server in `notification_settings`
(database.md), keyed by the native account ID. The primary API reads/writes
them (api.md, "Notification settings"). Every change is pushed as
`notification_settings_updated` to the user's sockets, so their other sessions
follow at once. Later connections load the list on `ready`.

**Client.** `stores/notificationSettingsStore.ts` keeps the current account's
settings, with distinct native space/channel key namespaces. The
list is loaded on `ready`; pushes and the response to the
user's own change are merged last-write-wins on the server's `updatedAt`, and
a push that lands while a list is loading is merged over the list rather than
lost. The entries of an instance go when it is removed
(`removeInstanceSpaces`) and all of them on sign-out (`resetUserStores`). One
timer fires at the nearest end of a timed mute and bumps the store's `clock`,
so the muted indicator and the open controls update at that moment; the
filter itself compares `mutedUntil` with the time of each message.
`hooks/useNotificationSettings.ts` resolves a channel's origin and space from
the space-channel index (`getChannelNotificationPolicy` for event-time code,
`useChannelNotificationPolicy` for render). A channel the index does not know
yet resolves to the defaults.

**Applied in one place.** `messageAlertsUser` reads the channel's policy and
passes it to `isMessageAlert`, so `message.ogg` and the OS notification follow
the same settings. Do Not Disturb then applies on top, as before.

**UI.**
- The channel header's bell (`ChannelNotificationButton`) opens a `.glass`
  popover (`ChannelNotificationPopover`) with the channel's level (including
  "Space default (…)") and the mute options; while muted it shows the end and
  an Unmute button. The bell is crossed out while the channel is muted.
- "Notification settings" in the space context menu (desktop and mobile) opens
  the same controls for the space in a `.glass-modal` dialog
  (`NotificationSettingsModal`). On mobile, which has no header bell, the
  channel menu has the same entry for the channel. The dialog for a space
  also has a "Group mentions" section with the two suppress switches and a
  note that `@here` reaches the same members as `@everyone` and that
  mentions by name always notify. The channel popover does not show them.
- A muted channel shows a crossed-out bell in the channel list
  (`ChannelMutedIndicator`), for its own mute or its space's. Unread state and
  counts are unchanged by settings, as they are by Do Not Disturb. The one
  visible difference: a muted space draws its mention badge in
  `interactive-muted` instead of the notification colour (websocket.md,
  "Unread counts").
- Whether this device shows notifications at all is a switch of its own, in
  **Settings > Notifications** (push.md, "Client"). In a browser it starts off. It
  does not affect sounds.

The controls live in `components/notifications/`. Voice channels have no
bell; their text chat follows the space setting.

---

## Do Not Disturb

Three kinds are **alerts**: they draw attention to something another person did.
Every other cue is feedback on the user's own action or on the call they are
in. Only alerts are subject to the user's status.

| Alert kind (`AlertKind`) | Cue | OS notification |
|---|---|---|
| `message` | `message.ogg` | new-message notification (window unfocused) |
| `incoming_call` | `call_ringing.ogg` loop | "is calling you" notification (window unfocused) |
| `friend_request` | none | "wants to be your friend" notification (window unfocused) |

**Rule.** While the user's status is `dnd`, both outputs of every alert kind
are withheld. `online` and `idle` do not suppress anything, and neither does an
unknown status (no user loaded yet).

**What still happens on `dnd`:**
- Unread state, unread counts and the app badge keep
  updating. They are silent and are not routed through the gate.
- The in-app incoming-call card still appears, so the call can be answered;
  only the ringing loop and the OS notification are withheld.
- Own-action and in-call cues are untouched: mute/unmute, deafen/undeafen,
  camera, join/leave/disconnect, stream started/ended, watcher cues, and the
  outgoing `call_calling` loop.

Messages follow Discord, where Do Not Disturb silences notifications and their
sounds while badges keep counting. Calls are withheld too because the ringing
loop is the most intrusive cue the app has, and the call is not lost: the card
stays visible and the caller keeps hearing `call_calling` until it is answered
or times out. Letting calls through Do Not Disturb would be a change to the
`incoming_call` case of `isAlertAllowed`, not to any call site.

**Ringing is a state, not an event.** The `call_ringing` loop plays exactly
while a call is waiting and `incoming_call` alerts are allowed. `SoundController`
re-evaluates that on every voice-store tick and on every change of the user's
own status, so switching to `dnd` mid-ring stops the loop at once, and leaving
`dnd` while the call is still ringing starts it. The loop stands for "a call is
waiting for you right now"; a user who just left Do Not Disturb has asked to be
reachable, and the call they would otherwise miss is still there. The OS
notification is different: it is one-shot at the start of the call and is not
raised again when the user leaves `dnd`, because the in-app card already shows
the waiting call.

**One decision point.** The rule lives in `isAlertAllowed(kind, selfStatus)`
(`packages/shared/src/messageAlerts.ts`, pure). Callers never test the status
themselves: they raise an alert through `playAlertSound(kind)` or
`showAlertNotification(kind, ...)` (`utils/alerts.ts`), which read the status
at the moment of the alert, so a status change applies to the next alert
without re-subscribing. A new alert source gets a new `AlertKind`, and the
compiler then requires `isAlertAllowed` and the kind-to-cue table to cover it.

**Whose status.** The gate reads the user's chosen status through
`selectMyChosenStatus`, from the account that owns it. Which account that is,
and why no other instance's view of the user counts, is stated once in
activity-presence.md ("The client's copy of the user's own status"). One status
covers every connected instance, as it does in Discord.

**Desktop.** The gate runs in the renderer, before `window.backspace.showNotification`
is called; the preload and main process are unchanged. Any desktop build works
with it, and the rule reaches desktop users when their instance serves the new
renderer, not when the app updates. The main process's own update-available
notifications are not chat alerts and do not consult the status.

## App badge

The number on the app's icon (`hooks/useAppBadgeCount.ts`) is what waits for the
user: unread direct messages, unread mentions in spaces and pending friend requests,
the same numbers the space sidebar shows. Other unread messages in spaces do not count.
It is drawn by the desktop app (desktop.md, "App badge") and by an installed web app
whose browser has the Badging API. It is only updated while Veyvox runs.

---

## Mechanism Notes

### Effective-mute / deafen gating

`SoundController` computes `effectiveMuted` and `effectiveDeafened` on each
voice-store transition. The formulas mirror `useLiveKit.ts` (line ~322):

```
effectiveMuted    = isMuted    || spaceMutedUserIds.has(key) || permissionMutedUserIds.has(key)
effectiveDeafened = isDeafened || spaceDeafenedUserIds.has(key)
```

Where `key = "${spaceId}:${userId}"` for the current voice channel.

**LK-connect-boundary rule:** the cue only fires when **both** the previous and
current samples were captured while `isLiveKitConnected === true`. This prevents
a phantom mute cue on join (where you might be pre-muted by a moderator before
ever entering the channel — the `effectiveMuted` flag flips true *after*
connect because the keyed lookup resolves only once `currentVoiceChannelId` is
set). Mid-call mod-mute remains audible.

### Mute/deafen cue selection

Deafening is not independent of muting: `voiceStore.toggleDeafen` flips
`isMuted` together with `isDeafened` in a single atomic `set()` (deafen ⇒
muted, undeafen ⇒ unmuted), mirroring Discord. SoundController samples both
effective states on the same store tick, so firing a cue per changed flag would
play `mute` **and** `deafen` at once when the user hits deafen.

`selectVoiceStateSound(prev, next)` (`utils/voiceSoundTransitions.ts`) resolves
this to a single cue: if the deafen state changed it returns `deafen`/`undeafen`
and the coincident mute change is treated as a side effect and suppressed;
otherwise a mute change returns `mute`/`unmute`. Pure helper, unit-tested.

### Viewer-side watch feedback

`stream_user_joined` / `stream_user_left` also play on the **viewer's own**
machine as feedback for an explicit watch/stop action, via
`handleViewerWatchToggle` in `StreamTile.tsx` — the same chokepoint that
broadcasts the `stream_watch` ping. The cue is played directly (not derived
from a `watchingStreams` diff) for two reasons: (1) automatic teardown paths
(streamer stops sharing, participant disconnect) mutate `watchingStreams`
without being the viewer's action and must stay silent on the viewer side —
they already get `stream_ended`; (2) a direct local play is independent of the
data-channel round-trip to the streamer, so the viewer gets identical feedback
on every platform (Safari and the Electron desktop app alike). This is
orthogonal to the streamer-side diff below, which fires on a *different*
machine for that streamer's watcher set — the two never double on one client.

### Playback envelope (anti-pop)

`AudioManager.playSound` wraps every cue in a short gain envelope — a 10ms
fade-in on start and (for non-looping cues) a 10ms fade-out before the buffer
ends. Starting a buffer at a non-zero sample amplitude produces an audible
click/pop; the envelope removes it. Most noticeable on the looping call cues
(`call_calling` / `call_ringing`), which previously popped on every start.
Mirrors the envelope already used by `playTestTone`.

### Viewer tracking — data-channel protocol

LiveKit JS 2.17 does **not** expose per-subscriber events on the publisher
side: `LocalTrackSubscribed` only fires for the *first* subscriber and has no
unsubscribe twin; there is no public `numSubscribers` API. Veyvox uses a
small data-channel ping instead, mirroring the existing `deafen` pattern in
`useLiveKit.ts`.

**Wire format** (`streamWatchProtocol.ts`), the watch ping and the sharer's share signals:
```ts
interface StreamWatchPayload {
  type: 'stream_watch';
  target: string;           // sharer's user id as the viewer's client lists it
  targetIdentity?: string;  // sharer's LiveKit identity (optional, see below)
  watching: boolean;
}

interface ShareSignalPayload {
  // sender is the sharer; no other fields
  type: 'stream_republish' | 'stream_resume' | 'stream_stop';
}
```

`stream_resume` (the sharer's full reconnect published its share again) and
`stream_stop` (the share ended for good) let a viewer that was watching watch
again after a full reconnect; they are described in `docs/systems/voice.md`
(Screen Sharing, "Viewers across a full reconnect"). A viewer that resumes
sends `stream_watch { watching: true }` without a cue of its own; on the
sharer's side its own full reconnect keeps viewers that come back in the
watcher set, so they play no `stream_user_left` / `stream_user_joined` pair.

`stream_republish` is sent by a sharer right before a codec change unpublishes
its screen share to publish the same capture again (`republishScreenShare`).
It does not touch the watcher sets. It tells viewers that the removal that
follows is not the share ending. They keep watching, the sharer stays in the
`participants[].isScreenSharing` set across the gap on every client including
its own, and so **neither `stream_ended` nor `stream_started` plays for
anyone**, and the sharer's watcher set survives. If no new publication arrives
within 15 s, the share ends and `stream_ended` plays then. What
`isScreenSharing` means on each side, the receiving state machine and the
mixed-version rules are in `docs/systems/voice.md` (Screen Sharing → "A share,
not a publication" and "Viewers across a republish").

**Senders.** `StreamTile.tsx` is the **only** broadcast site, and only on
explicit user actions:
- "Watch Stream" / "Stop Watching" context-menu items.
- Click-to-watch handler.

The viewer-side automatic-teardown paths in `useLiveKit.ts`
(`LocalTrackUnpublished` for self, `TrackUnpublished` for the streamer's
removed track) call `voiceStore.unwatchStream` directly and **do not**
broadcast. This is deliberate: if they did, a streamer who just stopped
sharing would receive a flurry of `watching: false` pings from every former
viewer and play `stream_user_left` on top of their own `stream_ended` cue.

**Keys.** `voiceStore.streamWatchers` maps the sharer's LiveKit identity to
the set of watcher LiveKit identities. Identities on both sides, because a
user id is per instance while the identity is the one string every client in
the room knows a participant by. Viewers send `streamWatchFor(sharer, watching)`
(`streamWatchProtocol.ts`), which carries both `target` (for sharers that
predate `targetIdentity` and read only that) and `targetIdentity`.

**Receiver.** `useLiveKit.handleDataReceived` parses the payload, resolves the
key with `streamWatchKey(payload, participants)` and calls
`voiceStore.recordStreamWatch(sharerIdentity, watcherIdentity, watching)`.
`streamWatchKey` takes `targetIdentity` when present; for an older viewer's
ping it takes the identity of the participant this client lists under
`target`, and drops the ping (null) when nobody is listed under it.
`SoundController` finds its own entry through the local participant
(`isLocal`), not an account id, watches `streamWatchers[that identity]` for
diff transitions and fires the streamer-only sounds.

**Crash / drop cleanup.** `RoomEvent.ParticipantDisconnected` evicts the
disconnecting participant identity from every watcher set
(`voiceStore.evictWatcher`). The `stream_user_left` cue plays on the streamer
side at that point. A disconnect seen while the room is not `Connected` may be
the room's own full reconnect dropping everyone, so nothing is evicted then.
Every return to `Connected` runs `voiceStore.retainWatchers`, which drops the
viewers not in the room: those that did not come back after a full reconnect,
and a viewer that really left during a signal resume (whose signal is live
again before the room is `Connected`).

**Self-stream-end suppression.** When the streamer themselves stops sharing
(a real stop; a codec republish is not one, see above),
SoundController detects this in the same set-diff that fires `stream_ended`
and synchronously calls `clearStreamWatchers(ownIdentity)` (the identity it
was last listed under, since the list is empty after a disconnect). The watcher diff is
gated on `selfIsSharing` (which is now false), so neither the outer
subscriber tick nor the re-entered subscriber tick triggered by the clear
fires any per-watcher sound. The same gate also makes a stop-then-restart
cycle fire `clearStreamWatchers` on `selfStreamJustStarted`, dropping any
stale watcher entries from the previous run.

**Why not `LocalTrackSubscribed`?** Insufficient: fires only for the first
subscriber and has no unsubscribe counterpart in LiveKit JS 2.17.

**Showing the viewers.** The same watcher set is shown to the sharer on its
own stream tile: `StreamWatchersBadge` (`components/voice/`), next to the
LIVE badge, shows an eye and the count. Clicking it opens a `.glass` popover
with the viewers' avatars in a grid (six per row, two rows, then it scrolls).
On desktop a viewer's name shows in a tooltip on hover, with no delay. On a
touch layout (`uiStore.isMobile`, where `Tooltip` renders nothing) tapping an
avatar shows the name under the grid. `streamWatchersOf`
(`utils/streamWatchers.ts`) maps the identities to `participants[]`, in the
room's participant order, skipping an identity no participant is listed under
yet. It is rendered for the local share only. The pings are room-wide, so other
clients fill entries for other sharers too, but a client that joined mid-share
never heard the earlier pings, and its count would be wrong. So only the sharer's
own entry is complete. A viewer whose ping cannot be placed (an older client
naming the sharer by an id this client does not list) is missing from the
count as it is from the cues.

### Room-scoped watcher identity

LiveKit data channels stay inside the connected room. Watcher sets use the
room's participant identity, and the sharer identifies itself through the local
participant (see Keys and Receiver above). Native account IDs determine people;
the client performs no cross-server identity projection or signaling relay.

---

## Settings

| Key | Type | Default | Storage |
|---|---|---|---|
| `voiceStore.soundEffectVolume` | number 0–200 | 100 | persisted |
| `voiceStore.messageSoundAllChannels` | boolean | false | persisted |

UI lives in `VoicePanel.tsx` for both today.

> **Long-term placement note:** `messageSoundAllChannels` is conceptually a
> notifications preference, not a voice preference. It currently lives in the
> Voice settings panel because that's where `soundEffectVolume` already lives.
> When a Notifications settings panel is added, both this toggle and the
> SFX volume slider should move there.

---

## Out of Scope (no existing audio file)

The following events do not have an audio file in
`packages/web/public/sounds/` and are intentionally **not** wired. Adding any
of them is a future change that requires sourcing new audio:

- DM call accepted / connected (the moment ringing transitions to active)
- DM call missed / declined / ended-remotely
- Moderator move-to-channel / kick-from-voice (the LK disconnect already plays
  `disconnect.ogg` for forced disconnects)
- Friend request received / accepted
- Mention-everyone / @here (Veyvox doesn't currently parse these)
