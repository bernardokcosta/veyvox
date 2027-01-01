# System sounds and alerts

Which sounds the app makes, and when somebody is told about something.

| Where | What |
|---|---|
| `crates/ui/assets/sounds/` | the sounds, Ogg Vorbis, made for Veyvox |
| `crates/call/src/engine/sound.rs` | `Cue`, the list of them |
| `crates/ui/src/calls/cues.rs` | which ones a call makes, from the difference between two moments |
| `crates/ui/src/calls/phone.rs` | plays them, and rings |
| `crates/client/src/world/alerts.rs` | whether a message is worth an alert, and the number on the icon |
| `crates/ui/src/alerts/` | what this device adds: what is looked at, the texts, taking notifications back |
| `crates/services/src/push/alerts.rs` | the same rule on the server, for clients that are closed ([push.md](push.md)) |

Clips that people add to a space are in [soundboard.md](soundboard.md). A game brings its own sounds
([games-platform.md](games-platform.md#sound)).

## The sounds

| File | When | Who hears it |
|---|---|---|
| `mute`, `unmute` | one is muted now, or not any more, whoever did it | oneself |
| `deafen`, `undeafen` | the same with hearing | oneself |
| `camera_on`, `camera_off` | the own camera | oneself |
| `filter_on`, `filter_off` | one lets noise be taken out of the own voice, or not any more, in a call or not | oneself |
| `user_join` | somebody joined the call, oneself included | everybody in it |
| `user_leave` | somebody else left it | everybody in it |
| `disconnect` | one left it, or a return failed | oneself |
| `stream_started`, `stream_ended` | somebody began or stopped sharing, oneself included | everybody in the call |
| `stream_user_joined`, `stream_user_left` | somebody began or stopped watching | the sharer; whoever clicked to watch hears it too |
| `call_ringing` | a direct call waits for an answer, again and again | who is called |
| `call_calling` | the same | the caller |
| `message` | a message that alerts, see below | oneself |

**Volume.** 80 % of what is chosen in Settings > Voice (0 to 200 %, usually 100), and the output volume on top. With 0
nothing is played. They go to the chosen speakers.

**Rules of a call:**

- Muted means muted by oneself, in the space or for lack of a permission, but not because of the AFK channel.
- `mute` and `deafen` need a call before and after. Somebody who is muted before they join hears nothing of it.
- Deafening mutes too. Then only `deafen` is heard, and coming back only `undeafen`.
- Reconnecting is not leaving. What others do meanwhile makes no sound afterwards; a return that is given up makes
  `disconnect`.
- Several who come at once make one sound each. Leaving a call does not sound as if the others left.
- When a share ends the sharer hears `stream_ended`, and not that everybody stopped watching. Who watches goes only after
  2 s, so a share that is sent anew makes no sound ([voice.md](voice.md#shares-of-others)).
- Whoever watches hears `stream_user_joined` and `stream_user_left` only from their own click. A share that ends by itself
  has `stream_ended`.

## Which messages alert

One rule for the sound and for the notification, `World::alerts`:

- Never one's own, and never the lines of the system in a space (a poke is one) or about a pinned message.
- Always in direct and group conversations.
- In a space by the level of the channel, or else of the space:

| Level | Any message | `<@id>` of oneself | `@everyone`, `@here` | A role one has |
|---|---|---|---|---|
| `all` | yes | yes | yes | yes |
| `mentions`, the usual one | no | yes | unless `suppressEveryone` | unless `suppressRoles` |
| `nothing` | no | no | no | no |
| muted channel or space | no | no | no | no |

- **What is looked at does not alert**: the open conversation while the window is in use. No sound, no notification,
  wherever it is scrolled to.
- **Mentions of many** count only if the server says that the author may do it (`mentionEveryone`, `mentionRoleIds`; see
  [permissions.md](permissions.md)), never from the text. The owner of a space has the role `owner`.
- **A sound for every message** can be chosen. It makes `mentions` sound like `all`, and changes neither the other levels
  nor the notifications. It counts for the device, not for the account.
- In the first second after the start nothing alerts: what comes then was there before.
- **A poke** never alerts. Its animation in the open channel is not shown on Do Not Disturb, in a muted channel or on
  `nothing`, except to whoever poked.

## Notification settings

A level (`all`, `mentions`, `nothing`) and a mute (for 1, 8 or 24 hours by the clock of the server, or until lifted) for
each space and each channel. A channel without a level has that of its space, and it is muted while either of the two is.
`suppressEveryone` and `suppressRoles` exist only for a whole space.

They belong to the account: the server keeps them in `notification_settings`, sends them with `ready`, and tells the other
devices with `notification_settings_updated` ([spaces.md](spaces.md)). They are set with the bell of a channel and in the
menu of a space or channel (`crates/ui/src/windows/notifications.rs`). A muted channel has a crossed-out bell in the list.
Unread marks and counts are not changed by any of it.

Whether this device shows notifications at all is a switch of its own in Settings > Notifications. It does not change the
sounds.

## Notifications of the system

| Alert | Sound | Notification |
|---|---|---|
| message | `message` | author, place and text |
| incoming call | `call_ringing`, as long as it rings | who calls |
| friend request | none | who asks |

- Only while the window is not in use.
- At most 100 characters of a message, without the marks of Markdown and with mentions as names.
- The line that a ringing call leaves in the conversation has none: the call has its own. A second call while one rings
  has none either.
- It is taken back once the conversation was seen, here or on another device, and when the ringing ends.
- What it looks like and what its buttons do depends on the system: [clients.md](clients.md#the-operating-system),
  [mobile-native.md](mobile-native.md#notifications).

## Do Not Disturb

While somebody's status is `dnd` neither the sound nor the notification of the three alerts comes. `idle` changes nothing.

- Unread marks, counts and the number on the icon go on.
- The card of an incoming call is still shown, so it can be answered, and the caller keeps hearing `call_calling`.
- The sounds of one's own actions and of the call one is in stay.
- **Ringing is a state.** Switching to `dnd` stops it at once, and leaving `dnd` while the call still waits starts it. The
  notification comes only once, when the call begins.

## App badge

The number on the icon is what waits (`World::waiting`): unread direct messages, mentions in spaces, and people who want to
be friends. Other unread messages in spaces do not count. Where it is shown is in
[clients.md](clients.md#the-operating-system).

## Without a sound

On purpose nothing is heard when a direct call is accepted, declined or missed, when a moderator moves somebody, or when a
friend request comes or is accepted. `@everyone` and roles have no sound of their own.

## Adding one

Put the file into `crates/ui/assets/sounds/`, add it to `Cue`, and let `crates/call-host/src/clips.rs` and
`crates/web/src/calls/clips.rs` know it. A new kind of alert belongs into `Alert::of`, so that Do Not Disturb and what is
looked at count for it.
