# Android client

The Android-only APK opens the selected instance's web client in Android
System WebView. Its chat, spaces, DMs, settings, games and call controls
are the same `MobileShell` used by a mobile browser. The server chooses
the web version delivered to the app. See [mobile-ui.md](mobile-ui.md).

## Supported Android versions

The APK installs on Android 9 and later. Android 10 to 17 is the range every
change has to work on; the two ends are what to test. The web client runs in
the phone's System WebView, which can be as old as Chromium 74 (the one Android
10 shipped with):

- `build.target` in `packages/web/vite.config.ts` lowers the syntax, audio
  worklets included. A script served as a file, past the build, is not lowered:
  import it through a `*.worklet.ts?worker&url` module instead.
- `platform/legacyEngine.ts` adds the missing APIs before anything else runs.
- The `legacyEngine` plugin in `tailwind.config.js` replaces flex `gap`,
  `aspect-ratio` and `inset` where they are missing. It spaces elements only: a
  text label beside an icon goes in its own `<span>`.
- `globals.css` makes glass opaque where `backdrop-filter` is missing.

## Native shell

- `packages/mobile/android/src/VeyvoxActivity.java` owns WebView lifecycle,
  navigation, Android system bars, camera/microphone permissions, file
  picking and ordinary same-origin downloads.
- `packages/mobile/android/src/ShellTheme.java` colours the system bars and the
  window background after the theme on screen, and keeps it for the next start.
  Until a page reports one, it follows the system.
- `packages/mobile/android/src/InstancePicker.java` supplies the native,
  localized server address and connection recovery screens.
- `packages/mobile/android/src/ServerAddress.java` canonicalizes the origin,
  rejects embedded credentials and keeps permissions scoped to the active
  server. Back follows web history, then opens the server picker.
- The Activity handles rotation, folding, keyboards, the system theme and
  window resizing itself, because recreating it destroys the WebView and any
  call in it. A new font scale or display density still
  rebuilds the screen, except during a call.
- `RendererRecovery.java`: when Android ends the WebView renderer, the shell
  opens the last page of the selected server again, at most twice a minute;
  after that it shows the connection error screen. A renderer lost in the
  background is restored when the user returns. The page address stays in
  memory and is forgotten when the server changes.
- The shell expects HTTPS for hosted media, honors Android permission prompts,
  cancels invalid TLS certificates and allows only same-origin GET/HEAD for
  top-level documents. The Veyvox web client submits mutations through its API.
  A user-tapped external HTTP(S) link goes to the system link handler. Explicit
  HTTP instances show a confirmation; Android denies media access to insecure
  origins other than loopback. International domains require their ASCII
  spelling; IPv6 literals are normalized to the Chromium serialization.
- The APK declares `MODIFY_AUDIO_SETTINGS` so Chromium can select a
  communication audio device. Microphone access still requires Android's
  `RECORD_AUDIO` runtime grant and consent for the selected origin.
- Session identity, REST, WebSocket and the media of calls remain in the web client.
  The shell stores the chosen server address; it does not own or inject
  the web login token. Native media permission is limited to the active
  document's origin and requested Android resources.
- `AndroidFilePicker.java` gives the selected top-level page a `file-picker-v1`
  message port. The web platform adapter in `platform/androidFilePicker.ts`
  uses the Android document picker for the existing file inputs. Chosen
  files are read through unguessable, single-use local URLs scoped to the
  same origin; their bytes are never read by the instance server before the
  web client performs its normal upload. Each selection can stage up to
  ten known-size files totaling 100 MiB; local reads are bounded by the
  reported size and the client cancels them on navigation. Android denies the legacy WebView
  file callback because it cannot identify the requesting frame. Attachments
  therefore require a web version with the Android file-picker integration.

- `AndroidScreenShare.java` + `ScreenShareService.java` give the selected
  top-level page a `screen-share-v1` message port on Android 10+ (API 29+) over
  secure media origins. Each share requests fresh `MediaProjection` consent,
  starts a `mediaProjection` foreground service with a Stop action before
  obtaining the projection, registers `MediaProjection.Callback.onStop` before
  creating the virtual display, and streams bounded latest-frame JPEG payloads
  in-process through a single-use same-origin `shouldInterceptRequest` path
  (`/__veyvox_android_screen/<uuid>`). The web adapter
  `platform/androidScreenShare.ts` paints frames onto a canvas and publishes
  `canvas.captureStream()` in the running call as its `screen`,
  keeping one visible participant and the standard
  `STREAM`/AFK/stop lifecycle. When the bridge is unavailable (older APK or
  insecure HTTP), the web client disables Android screen sharing with a clear
  reason instead of falling back to `getDisplayMedia`.
- The capture is at most 1920 px on its longer side, 1280 px before Android 12.
  `ScreenShareService` measures the real display and follows rotation and
  folding by resizing the same virtual display; the canvas takes the shape of
  each frame. A frame that comes too soon for the frame rate is sent when its
  turn comes, so a screen that stops moving is never left on an old picture.
  From Android 14 the system dialog offers the entire screen first.
- `AndroidHost.java` gives the same top-level page a `host.v1` port
  (`platform/androidHost.ts`) for everything else Android has to do for the
  client. It follows the rules of the other ports: selected origin only, every
  message checked again, 4 KB at most, closed on navigation. The shell opens
  with `ready { version: 1, apiLevel, alerts }`, where `alerts` lists the
  conversations that already have a notification. Both sides ignore a message they do
  not know and the client sends nothing before `ready`, so any client works in
  any APK; a new capability adds a message, never changes one.

  | Message | Direction | Meaning |
  |---|---|---|
  | `labels { labels }` | page to shell | Notification text in the language chosen in Veyvox; `strings.xml` (en, pt) covers the time before it |
  | `call { active, title, text, muted, canToggleMute }` | page to shell | The call the client is in, or `active: false` |
  | `call-action { action, channelId? }` | shell to page | `mute`, `unmute` or `leave` from the call notification; `accept` or `decline` from the ring of `channelId` |
  | `notify { kind, title, body, channelId, spaceId, userId }` | page to shell | Show a notification: `dm`, `mention`, `channel` or `incoming_call` |
  | `clear { channelId }`, `clear-call`, `clear-all` | page to shell | Withdraw a conversation's notification, the ring, or everything |
  | `open { channelId, userId, spaceId? }` | shell to page | A tapped notification |
  | `request { permission }`, `open-settings` | page to shell | Ask for `notifications` or `bluetooth`, or open the app's Android settings |
  | `permissions { notifications, microphone, camera, bluetooth? }` | shell to page | `granted`, `prompt`, `denied` or `blocked`; sent after `ready`, after an answer and on every return to the app |
  | `media-denied { reason }` | shell to page | Why a capture request was refused: `busy`, `system_blocked`, `system_denied` or `server_declined` |
  | `system-theme { dark }` | shell to page | The device's theme, after `ready` and when it changes. The WebView does not report it reliably (Chromium 74 not at all) |
  | `theme { dark }` | page to shell | The theme on screen, for the system bars |
  | `presentation { immersive, orientation, keepAwake }` | page to shell | The screen for a game: system bars hidden (a swipe shows them for a moment), `landscape` or `portrait` either way up or `any`, and a screen that stays on. Undone when the page goes away. The page sends it only when `ready` said `presentation: true` (from 1.18.4) |
  | `error { code }` | shell to page | `call_service_denied`: Android refused the call service |
- Real-device autofill, blob-based saves and internal Android audio capture
  still need platform integration before claiming full parity.

## Calls while the app is not on screen

`VoiceCallService` is a foreground service that exists only while the page
reports a call (`AndroidHostController`): from placing or joining it, through
reconnects, until it ends or the client gives up. It holds no media. The WebView
stays the only owner of the call; the service keeps the process from being
suspended and shows the ongoing notification (return, mute or unmute,
disconnect). The buttons go to the page, which runs the same actions as the
call controls and reports the result, so a moderator's mute removes the mute
button.

- Types (`CallServicePolicy`): Android 9 has none, Android 10
  `mediaPlayback`, Android 11 and later `microphone|mediaPlayback` once the
  microphone permission is granted. A call joined to listen only runs as
  `mediaPlayback`.
- It starts, or gains the microphone type, only while the Activity is on
  screen; Android refuses both from the background. A refusal is reported to
  the page and never ends the call.
- Without the notification permission the service still runs; Android 13 and
  later then list it only among the active apps.
- The camera is turned off when the app leaves the screen, because Android
  stops it there, and the client offers to turn it on again on return.
- Back at the start of the web history sends the app to the background during a
  call instead of opening the server picker. Swiping the app away ends the call.

Whether Android keeps two-way audio with the screen locked for a long call, and
what a manufacturer's battery saver does to it, depends on the device.

## Notifications

The page decides what alerts the user, exactly as it does for the browser and
the desktop app (sounds.md), and the shell only shows it. The switch is the
**Notifications** page of the app; the browser's own (push.md) is not shown here.
There is no push service: notifications arrive while Android keeps Veyvox running in the
background, and stop once it suspends or ends the process. A call keeps it
running.

- Each kind has its own Android category (`veyvox_dm`, `veyvox_mention`,
  `veyvox_channel`, `veyvox_incoming_call`). They have no sound of their own,
  because the page already plays Veyvox's.
- A conversation has one notification, replaced by its newest message. It is
  withdrawn when the conversation is read here or on another device, when it is
  opened, and when the account signs out. A ring goes when it is answered,
  ends, or after 60 seconds.
- On a locked screen that hides private content, only "New message" or
  "Incoming call" shows.
- A tap carries the server and the account. The shell ignores it if another
  server is selected, the page if another account is signed in. One that starts
  the app waits until the client has loaded.
- Accept only works from a notification of the running process: the Activity is
  exported, so any app could otherwise answer a call. Decline goes through a
  receiver no other app can reach.

## Permissions

Nothing is asked for at launch, and each permission is asked for once.

- **Microphone and camera** are requested on first use. Android's own dialog is
  the only one then: its answer also approves the selected server. Approvals are
  kept per server and per device kind (`approved-media` preferences), so later
  launches ask nothing. The app's own question appears only for another server,
  when Android already allows the device (`PermissionState.asksAboutServer`).
- Requests that arrive together, such as camera and microphone on joining, wait
  in a queue of eight and are answered one at a time. A refusal also answers the
  waiting requests for the same thing.
- After a refused microphone, joining a call does not ask again: the user joins
  as a listener, and the "Allow microphone" banner asks when tapped.
- **Notifications** are requested once per device after signing in
  (`AndroidNotificationPrompt`), never during a call, with Android's dialog only.
- **Bluetooth**, needed for a headset from Android 12 on, is requested in
  Settings, Android.
- **Screen capture** is the exception: Android requires consent for every share
  and gives apps no way to keep it.

In this WebView the Permissions API always answers `prompt`. The web client reads
the state through `platform/mediaPermission.ts`, which asks the shell.

"Only this time" in Android's dialog ends with the session, so Android asks again.

That page (`AndroidPanel`) shows each state, sends a test notification and opens
the Android settings, the only way back once Android stops showing its dialog.
A microphone or camera request that fails for that reason says so.

## Build and test

Use JDK 17, Android SDK platform 34 and build tools 34.0.0. The Java shell
and resources are packaged with AAPT2 and D8, without ABI-specific
libraries. The APK keeps application ID `io.github.bernardokcosta.veyvox`,
API 28 minimum, and a `versionCode` from the version (`scripts/versions.mjs`), in which a beta comes before its release.
The version is read from `packages/mobile/package.json`.

```bash
pnpm --filter @veyvox/mobile typecheck
pnpm --filter @veyvox/mobile test
pnpm --filter @veyvox/mobile build:apk
```

Output: `packages/mobile/dist/Veyvox-<version>-android.apk` and its SHA-256
sidecar. The Android workflow compiles unsigned, then signs in a different
step. Preview keys are disposable and cannot update APKs signed with another
key. Tag signing requires the dedicated secrets. The emulator installs the
same APK artifact, starts an isolated Veyvox server with its built web
client, and uses Android input to verify address paste, web login and chat.
