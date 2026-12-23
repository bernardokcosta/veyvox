# Android client

The Android-only APK opens the selected instance's web client in Android
System WebView. Its chat, spaces, DMs, settings, games and call controls
are the same `MobileShell` used by a mobile browser. The server chooses
the web version delivered to the app. See [mobile-ui.md](mobile-ui.md).

## Native shell

- `packages/mobile/android/src/VeyvoxActivity.java` owns WebView lifecycle,
  navigation, Android system bars, camera/microphone permissions, file
  picking and ordinary same-origin downloads.
- `packages/mobile/android/src/InstancePicker.java` supplies the native,
  localized server address and connection recovery screens.
- `packages/mobile/android/src/ServerAddress.java` canonicalizes the origin,
  rejects embedded credentials and keeps permissions scoped to the active
  server. Back follows web history, then opens the server picker.
- The Activity handles rotation, folding, keyboards, the system theme and
  window resizing itself, because recreating it destroys the WebView and any
  call in it. A new font scale or display density still rebuilds the screen.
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
- Session identity, REST, WebSocket and LiveKit remain in the web client.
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
  `canvas.captureStream()` into the existing LiveKit session as
  `Track.Source.ScreenShare`, keeping one visible participant and the standard
  `STREAM`/AFK/stop lifecycle. When the bridge is unavailable (older APK or
  insecure HTTP), the web client disables Android screen sharing with a clear
  reason instead of falling back to `getDisplayMedia`.
- Real-device autofill, blob-based saves, internal Android audio capture, and
  native Android notifications still need platform integration before claiming
  full parity.

## Build and test

Use JDK 17, Android SDK platform 34 and build tools 34.0.0. The Java shell
and resources are packaged with AAPT2 and D8, without ABI-specific
libraries. The APK keeps application ID `io.github.bernardokcosta.veyvox`,
API 28 minimum, and the same `versionCode` sequence as the earlier preview.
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
