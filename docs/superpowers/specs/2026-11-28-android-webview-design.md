# Android: use the Veyvox mobile web client

## Problem and decision

The Android preview redraws the product in egui. On a phone, the system status
bar overlaps the first screen, the navigation diverges from `MobileShell`,
and a call can signal without carrying media. Visual polish alone would leave
two implementations of every screen and would still require a media engine.

The Android APK will open the selected instance's actual responsive web client
in Android System WebView. `packages/web` remains the source of the screens,
state, and feature behavior. Android supplies the platform capabilities the
web content needs. This follows the desktop model of loading the selected
instance rather than using an APK-bundled copy of its UI. An older instance
continues serving its own version of Veyvox.

Alternatives considered: rebuilding in egui duplicates both presentation and
client behavior; a Chrome-installed PWA uses the existing presentation but
does not provide the Android APK's native integrations. An offline bundle
would also need a new cross-origin API and asset strategy.

## Independent deliverables

| Deliverable | Responsibility | Depends on |
| --- | --- | --- |
| `android-shell` | Open the selected instance and render the real mobile UI. Own Android insets, keyboard, back, links, files and lifecycle. | Existing web client |
| `android-calls` | Prove microphone, speaker, camera, remote video and opt-in screen sharing on Android. Keep Veyvox call, AFK and permission semantics. | `android-shell`, existing LiveKit integration |
| `android-distribution` | Build, sign, install and validate an Android test APK; verify vendor autofill and phone-specific integrations before claiming parity. | `android-shell`, `android-calls` |

## UI and Android boundary

- The instance picker is native and uses the Veyvox auth style. After selection,
  load the chosen instance's web login and mobile shell. Do not reproduce tabs,
  chat, drawers, settings, games, or call controls in a second toolkit.
- Loading, certificate errors and offline errors provide a way to retry or
  change the instance. Android Back follows web history and then the native
  instance flow. Landscape, gesture navigation, system bar insets, and the
  keyboard must leave the active field and primary action reachable.
- Keep the existing rule of one selected server and one web account/session.
  Never forward app credentials to another origin. Only the selected origin
  can navigate in the app or request native features. Open external links
  outside the app; cancel TLS errors, disallow mixed active content, and do not
  expose a generic JavaScript interface. Verify redirects and instance switches
  while any permission prompt or file chooser is open.
- Use Android's permission prompt for camera and microphone and match the
  request to the active origin. Production media uses HTTPS. A loopback
  fixture may use HTTP in emulator tests; any supported plain HTTP instance
  must show a clear unavailable state for secure-context features.
- Integrate the OS picker and authenticated downloads with the web transfer
  flows. Exercise paste, multi-line typing and native autofill on the actual
  web fields, and verify what Bitwarden, Google Password Manager and Samsung
  Pass do on supported devices. Inventory mobile web notifications and any
  other browser capability unavailable in WebView before calling the APK
  feature-complete.

## Real calls and screen sharing

The web client retains the existing LiveKit session for voice, camera, remote
video and viewing shared screens where the Android WebView supports it.
Validate these with a second participant who can hear and see the Android
publisher. Preserve mute/deafen, speaking indicators, room moves, reconnect
and AFK denial as working behavior.

The APK and served web client must negotiate the versioned
`screen-share-v1` capability for the active top-level page before showing
Android screen publication as available. The Android bridge must be scoped
to the selected HTTPS origin and reset capability state on navigation or
instance change. An older instance keeps its ordinary web features; the APK
identifies the required instance update in Android's app controls. A web
client that knows the capability displays a disabled Android publish action
with a reason when the bridge is missing or incompatible. It must not route
Android publication through `getDisplayMedia` as a fallback. Verify both an
older instance and a compatible one before sharing a candidate.

Android screen publication requires fresh `MediaProjection` consent for
every capture session. Run the capture in a foreground service declared
with the `mediaProjection` type and associated permissions for target API
34+. Register the projection stop callback before creating the virtual
display. Before choosing a media transport, prove that native capture can
publish into the active authorized call with one visible participant and
synchronizes start, cancel, stop, room changes and permission revocation
with the web controls. A system-initiated stop ends publication and updates
the web UI. Restart requests consent again; it never reuses the previous
projection token or display.
Prefer the existing LiveKit session and permission model. If transport needs
a separate scoped publisher or a native media session, review that contract
before adding it; the UI must never show a simulated stream or a second
occupant. Apply the same `STREAM` checks and lifecycle cleanup as desktop.

## Packaging and validation

- Preserve the app ID, adaptive icon, supported Android floor, APK naming,
  preview signature workflow and tag-only release credential isolation.
  Keep `versionCode` monotonic with existing APKs and verify installation
  over an APK signed by the same key.
  Replace the egui launcher as the APK entry point only after the WebView
  build passes the Android flow; Git history retains the preview.
- Run `pnpm build`, `pnpm lint`, and the affected web/server suites. The APK
  workflow installs the signed artifact and runs its own fixture-backed smoke
  on an emulator. Require a verified digest and evidence of actual web UI and
  keyboard interaction before sharing the candidate.
- Compare the APK and Android Chrome at the same instance, account and
  viewport: login, spaces, channel and DM chat, members, attachments,
  settings, Juno and the voice view. Capture portrait and landscape and check
  system bars, keyboard, navigation, and permission-denial paths.
- On a physical Android device, verify two-way audio, both cameras where
  available, remote video, AFK/moves, reconnect, and the three requested
  autofill providers. On Android 14 or newer, verify capture consent denial,
  a successful share with the foreground service running, an Android system
  stop, and a fresh permission prompt when sharing again. Confirm both sides
  see the stream stop. Record unsupported capabilities as gaps rather than
  counting emulated or signaled behavior as real.
- Test via an isolated instance and a preview APK. No release or change to
  the operational instance is part of this design.
