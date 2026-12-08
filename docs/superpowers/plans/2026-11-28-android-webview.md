# Android WebView Implementation Plan

> Execute inline, test each stage, then request one final review.

**Goal:** Ship a testable Android APK that opens the instance's real mobile client.

**Architecture:** An Android Activity owns the selected origin, system UI,
permissions, and native pickers. The served React client owns product screens,
session state, and its existing LiveKit connection.

**Tech Stack:** Android SDK/WebView, Java, Node tooling, existing React and LiveKit.

**Spec:** [Android WebView design](../specs/2026-11-28-android-webview-design.md)

## Constraints

Keep the app ID, Android API 28 minimum, release signing isolation, and existing
APK version code sequence. No production instance changes, release, or
federation. Native capabilities are explicit and tied to the active origin.

## Tasks

- [ ] **Android shell.** Add host tests of `ServerAddress` for normalization,
  exact origin, ports, malformed input and credential rejection. Replace
  `VeyvoxActivity` with a WebView host, native picker and origin-scoped Android
  media/file permission handling. Use the existing app icon and auth palette.
  Verify rotations, keyboard resize, Back and old-instance behavior.
- [ ] **APK and emulator.** Build the manifest, resources and DEX with the
  installed SDK in `packages/mobile/scripts/build-android.mjs`. Keep signing
  separate from compilation. Exercise the responsive web bundle against a
  disposable Veyvox server in the Android job, including login and a chat
  input, without preview-only screens. Check application ID, permissions,
  SDK floor, exact version code, signature and digest.
- [ ] **Native integrations.** Use existing web media permissions and file
  flows. Verify camera, mic and remote video with two participants. Negotiate
  capture only once the active call can stage and publish a real
  `MediaProjection` track under the same visible participant. Validate the
  capability mismatch and the system stop lifecycle before enabling it.
- [ ] **Delivery.** Run tooling, affected suites, build and lint. Review the
  complete implementation diff and verify the signed preview APK. Record tests
  that require a physical phone and actual autofill providers separately from
  emulator results.
