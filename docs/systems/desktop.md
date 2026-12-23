# Desktop & Electron System

Source files:
- `packages/desktop/src/main.ts` — Main process: window management, tray, IPC handlers, auto-update, deep links, app lifecycle
- `packages/desktop/src/preload.ts` — Context bridge: exposes the same API to the renderer as `window.veyvox` and `window.backspace`
- `packages/desktop/src/l10n.ts` — Native catalogs, explicit/Automatic preference mirror and OS UI-language resolution
- `packages/desktop/src/languageIpc.ts` — Sender-guarded language-only IPC registration
- `packages/desktop/src/instanceUrl.ts` — Saved instance URL: validation, storage and its sender-guarded IPC
- `packages/desktop/src/navigationPolicy.ts` — `will-navigate` allow/deny decision (see desktop-security.md)
- `packages/desktop/src/deepLinks.ts` — Deep-link validation (`normalizeDeepLink`)
- `packages/desktop/src/autoLaunch.ts` — Start-with-OS helpers and the Linux autostart entry
- `packages/desktop/src/userDataMigration.ts` — Profile name and the one-time profile move
- `packages/desktop/src/recovery.ts` — Recovery mode, tray and application menus (see Recovery Mode)
- `packages/desktop/src/nativeContextMenu.ts` — Native right-click menu
- `packages/desktop/src/badgeOverlay.ts` — Windows taskbar badge
- `packages/desktop/src/processPriority.ts` — Windows process priority
- `packages/desktop/src/screenSharePolicy.ts` — Screen enumeration gate, picker mode, preselection expiry
- `packages/desktop/src/sdrCapture.ts`, `sdrCapturePolicy.ts`, `sdrCaptureTransport.ts`, `sdrCaptureTypes.ts` — Windows SDR capture host
- `packages/desktop/src/systemAudio.ts`, `systemAudioCapability.ts` — Linux system-audio source and what a System Audio share carries
- `packages/desktop/src/updateCapability.ts` — Signature probe: can this build install its own updates
- `packages/desktop/src/updateStatus.ts` — Update status union, store, and the shared prompt predicate
- `packages/desktop/src/updateDismissal.ts` — Per-version dismissal persisted to userData
- `packages/desktop/src/updaterCache.ts` — Reclaims the updater download cache on manual-mode builds
- `packages/desktop/src/windowVisibility.ts` — Hide (fullscreen-safe on macOS) and reveal (restores from the Dock) the main window
- `packages/desktop/src/notificationRetention.ts` — Holds each shown native notification until it is clicked, closed or fails (see Notifications)
- `packages/desktop/src/activityDetector.ts` — Process polling, game dictionary loading/sync, local-source matching, the IPC activity overlay
- `packages/desktop/src/steamGames.ts` — Steam source: library manifests → install dirs
- `packages/desktop/src/flatpakGames.ts` — Flatpak source: Game-category apps and their sandbox files dirs
- `packages/desktop/src/gogGames.ts` — GOG source: ~/GOG Games metadata
- `packages/desktop/src/launcherGames.ts` — Heroic, Bottles and Lutris sources
- `packages/desktop/src/gameIcons.ts`, `peIcon.ts` — Local game icon lookup
- `packages/desktop/src/mediaDetector/` — Playing media per OS (listening/watching activity)
- `packages/desktop/src/activitySettings.ts` — `activity-settings.json`
- `packages/desktop/src/richPresenceIpc.ts` — local rich presence IPC server (see Rich Presence IPC Server)
- `packages/desktop/src/keybindManager.ts` — Global keybinds via uIOhook, native keycode mapping, press/release tracking
- `packages/desktop/src/globalShortcutsPortal.ts`, `portalShortcut.ts` — Wayland GlobalShortcuts portal
- `packages/web/src/stores/keybindStore.ts` — Client-side keybind persistence (Zustand + localStorage)
- `packages/web/src/hooks/useKeybinds.ts` — Keybind dispatch: Electron IPC bridge + web capture-phase fallback
- `packages/web/src/platform/electron.d.ts` — TypeScript declarations for `window.veyvox` / `window.backspace`
- `packages/web/src/platform/platform.ts` — `isElectron()` / `isElectronMac()` / `getElectronAPI()` helpers
- `packages/desktop/electron-builder.yml` — Build config, protocol registration, afterPack hook and publish target
- `packages/desktop/scripts/afterPack.js` — Native module cleanup (critical for builds), SDR payload check, macOS helper names, fuses, then macOS signing
- `packages/desktop/scripts/macSign.js` — Ad-hoc macOS code signing fallback (critical: without it the app will not launch)
- `io.github.TheZwiss.backspace.yml` — Flatpak manifest (offline x86_64/aarch64 source build)
- `flatpak/` — Flatpak launcher, desktop entry, AppStream metadata, and build instructions
- `packages/desktop/resources/games.json` — Bundled game dictionary seed (versioned)

## Veyvox 1.17.0 compatibility identities

The visible product and new installer basenames are Veyvox. Workspace names are
`@veyvox/*`; packaged desktop `name` remains `@backspace/desktop` so its updater
cache remains `@backspacedesktop-updater`. The appId/AUMID and desktop identity
remain `io.github.bernardokcosta.backspacefork`. The executable/bundle remains
`Backspace Fork[.exe/.app]`; macOS `CFBundleName` also remains `Backspace Fork`,
while `CFBundleDisplayName` is Veyvox. Debian keeps Package `backspace-fork`,
measured from the published 1.16.8 installer. These are explicit compatibility
exceptions, not current display branding. Do not rename them without proving
encrypted-profile and installed-replacement behavior on the affected platform.

Current clients resolve `window.veyvox ?? window.backspace` through
`getElectronAPI()`. Preload exposes the same bounded implementation under both
names; IPC channels, sender/frame/focus checks and the `backspace-sdr-frame`
transport remain unchanged. Both `veyvox://` and `backspace://` accept only the
supported join/channel routes. Main validates and emits the legacy scheme so
older hosted clients still understand it; old binaries do not acquire the new
OS registration from a web-client update. Deep-link listeners now return an
unsubscribe operation, with void-returning old shells still supported.

Linux keeps only its owned `backspace-fork.desktop` autostart entry. Its enabled
legacy Debian `/opt/Backspace Fork/Backspace Fork` path can refresh to
`/opt/Veyvox/Backspace Fork`; branded AppImage path changes use the same owner.
Missing/unreadable entries, Hidden/desktop-disabled flags and unrelated commands
are never recreated, re-enabled or overwritten. Windows/macOS OS-authoritative
startup preferences retain their existing flow.

Electron 45's `Browser::SetLoginItemSettings` is a no-op on Linux (despite the
old helper's assumption). The existing settings/refresh flow therefore writes
and reads only `backspace-fork.desktop` itself, using freedesktop Exec escaping;
Windows/macOS still use Electron. Flatpak remains portal-owned.

`node packages/desktop/scripts/run-rebrand-smoke.mjs` exercises the compiled
production preload, historical-path migration, persistent Chromium cookie and
IndexedDB, synthetic session/instances, Automatic language and foreign-frame IPC
refusal in a temporary profile. It creates no OS registrations/login items,
initializes no updater and blocks external requests. This fixture is not an
installed-NSIS/Debian/macOS replacement or hardware-acceptance claim.

The separate `scripts/verify-installed-rebrand.mjs` installer gate runs only on
explicitly opted-in **GitHub-hosted disposable** runners. It verifies pinned
Veyvox 1.17.0 installer digests, native architecture, NSIS GUID/path/shortcuts/AUMID,
Debian Package/desktop path or macOS bundle identity/path; launches the actual
installed main/preload; and compares measured cookie protection/persistence, synthetic session,
IndexedDB, instances and preferences after upgrade and repeat launch. Linux also
exercises the real AppImages with extract-and-run (no sandbox/fuse bypass).
OS-disabled startup is checked without auto-reenabling it. macOS disabling uses
the real ServiceManagement bridge. Hidden launch uses `--hidden`, not a real
reboot/login. Linux's baseline enabled autostart file is seeded at the OS boundary
to exercise path refresh independently of the baseline's settings UI. No claim of real-user
login, hardware/media acceptance or successful platform execution follows from
the existence of this gate: read its per-run reports before publication.

The current fixed baseline is `bernardokcosta/veyvox` `v1.17.0`, using eight
SHA-256 pins checked against the published installer bytes on 2026-11-10. The
historical 1.16.8 release became unavailable; the user approved this baseline
change after all six runner legs failed at its download, before executing the
candidate. No latest lookup, fallback, skipped security assertion or publication
is introduced. These jobs now measure Veyvox upgrades from 1.17.0; they do not
prove the unavailable pre-rebrand 1.16.8 migration path.

Cookie protection is measured, not inferred from Electron or branding. The
published 1.16.8 Linux binary and candidate initially measured cookie encryption
Disabled, matching Electron's default. The rebrand must not silently enable it
(a one-way transition) or disable it. The installed gate reads baseline/candidate
fuses with the pinned reader and requires exact equality, then checks persistent
cookie bytes and application recovery according to that mode. Plaintext
preservation is explicitly reported as plaintext, not as an encryption guarantee.
If a baseline is encrypted, the encryption/keyring checks remain mandatory.

macOS helper executable/bundle paths also retain the internal `Backspace Fork`
prefix, while their descriptive display names remain Veyvox. Electron resolves
these paths from the main `CFBundleName`; the packaging hook aligns them before
fuse flipping and final signing. Build and installed verifiers read the actual
helper plists/binaries so an internally mismatched, correctly signed bundle
cannot pass. See [desktop-security.md](desktop-security.md) for the boundary.

---

## Architecture Overview

### Windows SDR capture (integration in progress)

The 1.15.2 native work adds a bounded borderless-consent operation. It requests
Windows `Borderless` access only from a capture preparation, retains at most
eight pending/ready requests, shares one OS operation, and expires each Allowed
preparation after 30 seconds. Native start consumes that preparation once and
sets `IsBorderRequired(false)` before `StartCapture`; missing/denied preparation
cannot start the session. Consent has a separate 60-second bound and can be
cancelled without waiting for user input on the Electron event loop. This
main controller now awaits it during source preselection, rechecks focus and
document ownership, and confirms that exact source before accepting display
media. The installed web client requires the explicit `borderless: true`
capability marker and a successful typed preselection result, so a saved
Windows Force SDR preference cannot silently use an older bordered host.
Permission denial has a localized explicit retry; cancel/navigation invalidate
both pending consent and the one-use selection, including late Allowed replies.
The explicit `--mode borderless` fixture checks only its own window and records
OS-cropped outline evidence. It reports blocked rather than passing when the
host cannot open loopback audio; a native-free baseline distinguishes that
environment failure from the native capture path. Installed/ARM64/audio/HDR
acceptance must not be inferred from a module build or a property getter.

`native/sdr-capture/` contains a Windows SDK/Node-API conversion module under
development for opt-in HDR-to-SDR sharing. `sdrCaptureTransport.ts` imports its
SDR textures through managed Electron sharedTexture references; native storage
is retained until every renderer/GPU reference is released, with a three-frame
capacity. Raw handles stay in privileged code. Main/preload expose capability,
start/configure/stop and bounded ended messages. Acquisition needs a one-use
30-second grant from an accepted Force SDR preselection for the focused main
frame. Native code is loaded lazily from the host-owned architecture path;
missing packaged modules do not fall back to development paths. The web
quality controls now save opt-in Force SDR, recreate a staged preview when it
changes and lock the actual mode during a published share. Its track adapter
preserves audio, handles cancellation/direct stop and routes quality changes
to native capture. Ordinary capture remains unchanged on unsupported hosts.
Windows packaging copies only `native/sdr-capture/build/win32-${arch}/sdr_capture.node`
to `resources/sdr-capture/sdr_capture.node`; afterPack fails before fuse checks
if the payload is absent, contains extra files or has the wrong PE architecture.
`verify-sdr-capture-package.mjs --resources <path> --arch x64|arm64` independently
checks that payload without claiming it ran. CI calls the native workflow from
the required aggregate gate for both matching Windows hosts, builds/loads each
addon and packages/verifies each unpacked app without publishing. Actual
packaged boot/load, HDR and ARM64 GPU capture acceptance remain separate gates.

The experimental `capture_session` worker now captures an explicitly mapped
window/display with free-threaded FP16 WGC buffers, GPU-side source-peak
reduction, per-source white-level metadata, bounded output reservations and
monotonic frame timestamps. Its Node-API delivery queue holds at most one
pending frame plus one terminal error; stopping joins the worker before
retiring queued references. Output capacity follows the last texture reference
across stopped sessions. It does not acquire microphone/audio tracks.

`FramePacer` decides which source frames become output. Its deadlines advance by
a fixed interval, with a tolerance of a quarter interval (at most 2 ms) for
frames that arrive early. Restarting the clock at each frame instead loses every
frame that is slightly early: a 60 fps capture of a 60 Hz display fell to about
38 fps in simulation, and of a 144 Hz one to 48. A slot is used only by a frame
that was delivered, and after a stall the schedule restarts rather than sending
a burst. The source peak (a full-frame copy, a compute pass and a GPU wait) is
measured only for HDR sources; the SDR conversion never used it, so the
`invalid-frame` check that comes with it also covers HDR sources only.

Build with `node packages/desktop/scripts/build-sdr-capture.mjs --arch x64 --test`
from the repository root (or matching ARM64 host). The isolated synthetic
fixture uses its own temporary profile and a sandboxed, context-isolated
renderer. `--mode module` in `run-sdr-capture-smoke.mjs` verifies native loading
inside matching Electron only; `--mode synthetic` verifies GPU texture-to-video
transport. Neither substitutes for a real HDR display/received-stream test.
`--mode capture` tests only a fixture-owned window, including resize,
cancel/restart, callback-error, source-close and cleanup paths. It briefly
shows that controlled test window and does not capture unrelated content.
Capture mode uses the actual web track adapter/platform helper (type erasure
only), compiled production preload plus a reporting-only test bridge, the
production host controller and its narrow IPC registration. It
also exercises cross-document navigation and destruction after a real native
frame, with zero retained output references afterward. This does not replace
the real getDisplayMedia selection/audio/publication acceptance tests.

The `Native SDR foundation` workflow compiles and loads x64/ARM64 on matching
Windows runners without publishing installers. It does not run the C++ tests;
`--test` does, locally. Hardware capture, integration
and the release acceptance checks remain tracked in the approved 1.15.1
specifications and validation ledger.

### Disposable compatibility probe

`node scripts/probe-desktop-compatibility.mjs --listen 127.0.0.1 --port 3088
--output <absolute-new-temp-file>` serves an isolated, account-free diagnostic
page. In a disposable OS account/VM only, point a verified historical installer
at that local origin. It records bounded UA, known bridge-method presence,
getVersion/platform and update mode; it never logs authorization/cookies,
queries, arbitrary payloads or WebSocket auth/data frames. It does not invoke
updater checks/installs or acquire media. The app itself may check for updates
or register protocols at boot, so a new userData directory alone is not sufficient
isolation. See `scripts/fixtures/desktop-compatibility/README.md`.

Real 1.14.2/1.15.0 samples, active legacy-call/service-worker transition and
updater relaunch evidence are still absent. The diagnostic is not enforcement,
device attestation or proof that an already-valid media session is revoked.
No real historical-host acceptance is implied by the probe.

### Desktop startup

Installed-upgrade acceptance keeps the verified **1.17.0** baseline and all eight
pinned installer hashes. Only baseline seed phases write synthetic old peer keys
and opaque native work bytes. Candidate phases import the compiled production
storage-retirement module, require every old key absent, and compare native
token/cookie/preferences/work bytes without reseeding. Nine tooling tests exercise
these phase/report contracts; real installation, encryption and startup behavior
still require all six disposable hosted OS/architecture legs. They never run on a
developer's personal profile. Native-store ownership has separate web regressions;
opaque acceptance bytes are not proof of queued-message sending.

The public Veyvox rebrand does not rename the installed fork's runtime crypto or
profile identity. `initializeUserData` sets the internal name `Backspace Fork`
before resolving profile paths. It reuses that profile and migrates only the
historical `@backspace/desktop` path, never the official upstream `Backspace`
profile. An existing populated destination wins without merging accounts.
Missing and inaccessible/invalid paths are distinct: a migration/readability
failure exits before the window, session or updater is initialized rather than
silently opening an empty replacement profile. Cross-device migration uses an
exclusive sibling staging directory, promotes only a complete copy, and retains
the original safety copy. Uncommitted staging directories are never userData.

Operational failure reports use the serving instance's central diagnostic sink,
with a short-lived memory queue and no local log files. Existing recovery/update/
keybind callbacks supply safe status codes; there is no new privileged bridge or
mandatory startup check. See [diagnostics.md](diagnostics.md).

Desktop minimum-version enforcement has been removed. App routes and session
startup do not wait for instance policy or the installed-version bridge; policy
lookup failures cannot replace the application with a mandatory update screen.
The legacy minimum-version environment setting is ignored. Optional updater
prompts, settings and native recovery remain unchanged.

`App` starts the reference-counted pending-message orchestrator and tears it
down on unmount. Confirmed message receipts still settle without parsing a
response body, avoiding duplicate sends after teardown. Native session changes
and store resets invalidate late results; no peer bootstrap remains.
Transfers retain their ordinary explicit
pause, resume and cancellation behavior without a compatibility pause.

The desktop app wraps the Veyvox web client in Electron with:
- **Main process** (`main.ts`): Window lifecycle, tray icon, IPC handler registry, auto-update, deep linking, activity detection, keybind manager
- **Preload bridge** (`preload.ts`): Exposes one API as `window.veyvox` and `window.backspace` via `contextBridge` with full sandbox isolation (`contextIsolation: true`, `nodeIntegration: false`, `sandbox: true`)
- **Renderer**: The standard web client, detecting Electron through `getElectronAPI()` (`window.veyvox ?? window.backspace`)

The desktop package compiles to CommonJS (`module: "commonjs"`) targeting ES2022. Electron version: `^45.8.2` (43.4 or newer is needed to honor `restrictOwnAudio` in the custom screen-share handler, see [voice.md](voice.md#system-audio-loopback-shareaudio)).

---

## Window Management

### Device language

The renderer synchronizes its actual language preference, including `auto`, over
the existing `set-language` channel. Native `language.json` retains old concrete
choices; Automatic uses `app.getPreferredSystemLanguages()`, not formatting-region
or application locale. Menus refresh on focus/resume, and live mode survives a
failed disk write. All 25 language entries are released; the per-language flag
remains so a future language can land surface by surface without advertising
support early. Registration alone never advertised support.

The optional read-only `getSystemLanguages()` bridge returns only UI-language tags.
Both language channels require the live main window/main frame. All native HTML
loads receive effective language, preference mode and released-code query data;
recovery/picker relabel on Automatic refocus without reload, input loss or actions.
Old web clients can still send concrete strings. Old desktop binaries do not gain
native Automatic/25-language support merely by loading a newer web client.

### Creation (`main.ts:createWindow()`)

```
Default size: 1280 x 800
Minimum size: 940 x 500
Title bar: hiddenInset (macOS), hidden with titleBarOverlay (Windows/Linux)
Title bar overlay: dark theme until the page loads, height 32px
Background color: #313338
```

On Windows and Linux the overlay takes its background from the page's `theme-color`
(`did-change-theme-color`) and picks dark or light symbols to match
(`titleBarTheme.ts`), so it follows the web client's theme.

### State Persistence

Window state is saved to `{userData}/window-state.json`:

```typescript
interface WindowState {
  width: number;
  height: number;
  x?: number;
  y?: number;
  isMaximized: boolean;
}
```

| Event | Behavior |
|-------|----------|
| resize / move | Debounced save (300ms) via `saveWindowState()` |
| close | Immediate save before hide |
| maximize | Saves `isMaximized: true`; position/size stored from `getNormalBounds()` (pre-maximize geometry) |
| restore | Validates saved bounds against current displays; strips position if window would be off-screen |

Bounds validation (`validateWindowBounds`): Uses `screen.getDisplayMatching()` to find the nearest display, then checks if the window rectangle overlaps the display's work area. If not visible, position is stripped and Electron auto-centers.

### Close Behavior

Close does **not** quit the app. The `close` event is intercepted; the window is hidden instead, so voice and the WebSocket stay connected. The `isQuitting` flag gates actual destruction.

Hiding and showing go through `windowVisibility.ts`, shared by the close handler, the tray and the macOS `activate` event:
- `hideWindow()`: on macOS a window in native fullscreen first leaves fullscreen and hides on `leave-full-screen`. Hiding it while fullscreen would leave its Space black.
- `revealWindow()`: restores a minimized window before `show()` + `focus()`, since `show()` alone does not bring a window back from the Dock.

True quit only happens via:
- Tray menu "Quit"
- `app.quit()` (Cmd+Q on macOS)
- `before-quit` lifecycle event

### URL Loading Priority

1. `BACKSPACE_URL` environment variable (managed deployments)
2. Saved instance URL from `{userData}/instance-url.json`
3. No URL: loads `resources/instance-picker.html` (local HTML file)

Instance URL management functions: `loadInstanceUrl()`, `saveInstanceUrl()`, `clearInstanceUrl()` — all operate on `{userData}/instance-url.json`.
Saved selections are validated as HTTP(S) URLs without credentials/control
characters before use. Unsafe stored bytes are ignored, not deleted or migrated
into another profile.

### Interface Scale

The Appearance settings' interface-scale control is shared with the web client
(50–250%, saved locally). It uses root CSS zoom; the native title bar is not
scaled. `--titlebar-inset` is the single 33 px reservation (32 px drag region
plus 1 px divider), divided by interface scale. `App`, `SpaceSidebar` and
`ImagePreview` share it so fixed overlays and normal layout continue matching
the native controls at every scale. See `design-system.md` → Interface scale.

### Focus Tracking

Window `focus`/`blur` events send `window-focus-changed` (boolean) to the renderer via IPC. The web client uses this for notification suppression (no desktop notifications when the window is focused).

### External Links

`setWindowOpenHandler` intercepts all `window.open()` calls. HTTP/HTTPS URLs are opened in the default browser via `shell.openExternal()`. All popup windows are denied (`action: 'deny'`).

### In-Instance `/join/` Interception

`setWindowOpenHandler` intercepts HTTP(S) `/join/` links only when their origin
matches the actual current top-level URL read by main. It routes them through
`open-internal-route`; other HTTP(S) links open externally.

State plumbing:
- Main reads `webContents.getURL()` synchronously, reusing `isNavigationAllowed`.
  There is no renderer-maintained connected-origin trust set or setter IPC.
- `packages/web/src/platform/deepLink.ts` (`useDeepLinkHandler`) subscribes to `onOpenInternalRoute` and calls `navigate(path)`.

Predicate scope: exact current origin (scheme/host/port), no URL credentials.
External invitation hosts cannot create another authenticated session. Initial
selection and Change Instance remain main-owned `loadURL`/`loadFile` navigation.

Dev-mode caveat: if a developer runs Electron pointed at the Vite dev server (`http://localhost:5173`) while the API runs on `http://localhost:3005`, the window's current URL won't match the API origin and interception will not trigger. Production and standard-Electron-pointed-at-server dev are unaffected.

---

## Instance Picker

When no instance URL is configured, the app loads `resources/instance-picker.html` — a self-contained HTML page where the user enters their Veyvox instance URL. The renderer communicates the chosen URL back via the `set-instance-url` IPC handler.
All instance preference IPC requires the live main-window/main-frame sender.
Only the bundled picker may invoke the setter successfully; remote page code can
open the picker through the existing clear/Change Instance flow, not directly
persist a replacement. Validated choices retain HTTP development hosts and ports.
Saving failure prevents navigation. See [desktop-security.md](desktop-security.md).

After navigation (both to an instance URL and back to the picker), the main process forces Electron to re-evaluate drag regions by momentarily resizing the window (+1px then back).

### Non-destructive "Change Instance" navigation

The tray menu, macOS app menu, and recovery surface all include a "Change Instance" option. In the desktop app the web client's login page also shows "Current instance: <host>"; clicking the host calls `openInstancePicker()` (`packages/web/src/platform/platform.ts`), which sends the same `change-instance` recovery action, so it works with any desktop build that has the recovery bridge. This navigation is **non-destructive**: the saved instance URL is preserved when navigating to the picker. The picker's `init()` function reads the current saved URL via `getInstanceUrl()` IPC and, if one exists:

- Pre-fills the URL input with the current value.
- Shows a Cancel button (hidden by default; only shown when a saved URL exists).
- Switches the header copy from "Welcome to Veyvox / Connect to your instance" to "Switch instance / Connect to a different Veyvox instance, or cancel to stay."

**Cancel button behavior:** Clicking Cancel re-saves the existing URL via `setInstanceUrl` (idempotent) and navigates back to it. The saved URL is only overwritten when the user explicitly clicks Connect on a *different* URL. This means the user can always back out of an accidental "Change Instance" click.

**Loading state:** `setLoading(true)` — invoked when Connect is clicked — disables both the Connect button and the Cancel button to prevent a race between the `setInstanceUrl` calls.

---

## Auto-Launch (Start with OS)

Settings stored in `{userData}/auto-launch.json`:

```typescript
interface AutoLaunchSettings {
  openAtLogin: boolean;   // default: false; disk cache, NOT source of truth
  startMinimized: boolean; // default: true; disk cache on all platforms
}
```

### Source of Truth

The OS is the source of truth for `openAtLogin` on all platforms. Disk is used only to recover values Electron does not expose:
- **Windows:** OS-authoritative for `openAtLogin` (via `executableWillLaunchAtLogin`, which honours Task Manager's `StartupApproved\Run` disable). `startMinimized` is disk-cached: Electron writes `args: ['--hidden']` into the Run entry but never parses `args` back into `launchItems[]` (verified on Electron 45: always `[]`), so the entry's flag is write-only and reading it back always said "not minimized".
- **macOS:** OS-authoritative for `openAtLogin`. Disk-cached for `startMinimized` (no introspection available).
- **Linux:** OS-authoritative for `openAtLogin`. Disk-cached for `startMinimized` (we deliberately do not parse `Exec=` lines from `.desktop` files; out-of-band edits are rare and parsing shell-quoted strings is fragile).

Flatpak is the exception: Electron cannot register a host login item across the
sandbox boundary, so both auto-launch IPC handlers return disabled settings and
the renderer hides the controls. This is decided by the dedicated
`isSandboxed()` predicate and `is-sandboxed` IPC query, not by
`UpdateCapability`; sandbox restrictions and update ownership are independent
capabilities even though `FLATPAK_ID` currently affects both.

### Platform-Specific Implementation (`applyLoginItemSettings()`)

| Platform | Method | Key parameters | Rationale |
|----------|--------|----------------|-----------|
| macOS    | `app.setLoginItemSettings({ openAtLogin, args })` | `args: ['--hidden']` when `startMinimized` | Electron 45 (ServiceManagement) has no `openAsHidden`; see Hidden-Launch Detection for how a login launch is recognised |
| Windows  | `app.setLoginItemSettings({ openAtLogin, enabled, path, args, name })` | `enabled: openAtLogin`; `path: process.execPath`; `args: ['--hidden']` when `startMinimized`; `name: 'Backspace Fork'` | `enabled` is required to clear Task Manager's `StartupApproved\Run` disable when re-enabling. `path` scopes `executableWillLaunchAtLogin` to our entry. |
| Linux    | Writes or removes `<appData>/autostart/backspace-fork.desktop` (normally `~/.config/autostart/`) | `linuxAutoLaunchEntry(path, startMinimized)`: `Exec=` is `$APPIMAGE` when set, else `process.execPath`, plus ` --hidden` when `startMinimized` | Electron's Linux login-item API is a no-op. The fixed file name keeps one owned entry across updates |

### Startup Re-Apply

Nothing is re-applied at startup on Windows or macOS: that would overwrite changes the user made in Task Manager or System Settings. On Linux outside a sandbox, the owned entry is refreshed only when needed:

```
if linux AND not sandboxed AND saved.openAtLogin:
  entry = <appData>/autostart/backspace-fork.desktop
  if shouldRefreshLinuxAutoLaunch($APPIMAGE || execPath, entry):
    rewrite the entry with the current path
```

`shouldRefreshLinuxAutoLaunch` accepts only an existing, enabled entry whose path differs from the current one, and only for the renamed Debian directory (`/opt/Backspace Fork/Backspace Fork` to `/opt/Veyvox/Backspace Fork`) or from one branded AppImage (`Veyvox`/`Backspace-Fork`) to another. A missing entry, one with `Hidden=true` or `X-GNOME-Autostart-enabled=false`, and an unrelated command are left alone.

### Hidden-Launch Detection

Computed in `createWindow` (before the maximized-state restore, which needs it):
- `process.argv.includes('--hidden')` — primary signal; the Windows and Linux entries carry it when `startMinimized`.
- macOS only: `app.getLoginItemSettings().wasOpenedAtLogin` together with the saved `startMinimized`.

If either is true, the window is created but not shown (stays in tray). On Windows `maximize()` reveals a `show: false` window (verified on Electron 45), so a hidden launch with a maximized saved state re-hides synchronously right after the restore — before anything paints — and the maximized state survives for the first user-initiated show.

### Pure Helpers

Pure logic lives in `packages/desktop/src/autoLaunch.ts` with vitest coverage in `autoLaunch.test.ts`:
- `deriveStartMinimizedFromArgs(args)` — the one definition of the `--hidden` spelling; no longer read back from the OS (Windows never reports `args`).
- `parseExecPathFromDesktopFile(content)` — the path in the entry's `Exec=` line.
- `shouldReapplyAppImage(currentAppImagePath, recordedExecPath)` — whether a recorded path exists and differs.
- `shouldRefreshLinuxAutoLaunch(currentPath, entry)` — the startup refresh rule above; built on the two before it.
- `linuxAutoLaunchEnabled(entry)` / `linuxAutoLaunchEntry(executable, startMinimized)` — read and write the owned Linux entry.

---

## Tray Icon

### Icon Loading (`loadTrayIcon()`)

| Platform | Source | Notes |
|----------|--------|-------|
| macOS | `resources/tray-iconTemplate.png` (+ `@2x`) | Template image: solid black + alpha at 22×22 / 44×44; OS recolours for light/dark/active |
| Windows | `resources/tray-icon.ico` | Multi-size `.ico` (16/20/24/32/40/48); Windows + Electron auto-pick best size for current DPI |
| Linux | `resources/tray-icon.png` | Single 22×22 colored PNG (AppIndicator / StatusNotifier convention); no runtime resize |
| Fallback | Programmatic 16×16 BGRA buffer | Lavender circle (#7c6cf6); should not trigger now that templates ship populated |

All of them are produced by `scripts/gen-icons.mjs` from `assets/brand/veyvox-symbol.png`: a black silhouette for the macOS template, a flat lavender one for Windows and Linux. See `scripts/gen-icons.README.md` for the full output matrix and regeneration workflow.

### Context Menu

Built by `buildTrayMenuTemplate` in `recovery.ts` and rebuilt on every recovery/update state or language change.

| Item | Action |
|------|--------|
| Show Veyvox | `revealWindow()` |
| Hide | `hideWindow()` |
| Check for Updates… | `handleRecoveryAction('check-update')`; the label follows the update state and is disabled while one is checked, downloading or found. Absent when updates are `external` |
| Restart to Install Update / Download Veyvox X… | Only when an update is downloaded / available for manual download |
| Change Instance | Load picker (non-destructive — saved URL preserved), show + focus |
| Source code (AGPL) | Opens the source of the running instance |
| Quit | `requestQuit()`: sets `isQuitting = true`, stops activity and media detection, `app.quit()` |

Tray click toggles window visibility (show/hide).

---

## Deep Linking

Protocols: `veyvox://` and `backspace://`

Both are registered via `app.setAsDefaultProtocolClient()` and in `electron-builder.yml` under `protocols`.

### Platform Handling

| Platform | Mechanism |
|----------|-----------|
| macOS | `app.on('open-url')` event |
| Windows/Linux | `second-instance` event (via single-instance lock); deep link extracted from `commandLine` args |
| Cold launch | Deep link arg stored in `pendingDeepLink`, delivered after `ready-to-show` |

### Flow

1. `handleDeepLink(url)` passes the URL to `normalizeDeepLink()`, which accepts only `join/<code>[@host]` and `channel/<space or @me>/<channel>` under either scheme and returns the `backspace://` form. Anything else is ignored
2. If window exists: sends `deep-link` IPC to renderer, shows + focuses window
3. If app not ready: stores in `pendingDeepLink` for delivery after `ready-to-show`

### Single Instance Lock

`app.requestSingleInstanceLock()` ensures only one instance runs. Second launch:
- Deep link arg is forwarded to the existing instance
- Existing window is restored/shown/focused
- Second instance quits immediately

---

## Auto-Update

Powered by `electron-updater`. Loaded via `require()` (not import) for graceful
degradation when not available.

Source files:
- `updateCapability.ts` — measures whether this build can install its own updates
- `updateStatus.ts` — the `UpdateStatus` union, the `UpdateStatusStore`, and the
  shared "should we interrupt the user" predicate
- `updateDismissal.ts` — per-version dismissal persisted to userData
- `updaterCache.ts` — reclaims the download cache on builds that cannot install
- `packages/web/src/stores/updateStore.ts` — the renderer mirror
- `packages/web/src/components/ui/UpdateToast.tsx` — the prompt

### Update capability, and why it is measured rather than assumed

```
type UpdateCapability = 'auto' | 'manual' | 'external';
```

`getUpdateCapability()` (memoised, `updateCapability.ts`) decides in this order:

1. `isSandboxed()` (`FLATPAK_ID` set) → `external`. The package manager owns updates.
2. `!app.isPackaged` → `manual`. A dev build has no feed and must never offer to install.
3. Not darwin → `auto`. NSIS and AppImage apply unsigned updates without complaint.
4. darwin → run `codesign -d -r- <bundle>` and classify the designated requirement:
   - a bare `cdhash H"…"` → `adhoc` → `manual`
   - anything mentioning `anchor` or `certificate` → `identified` → `auto`
   - unreadable → `unknown` → `manual`
5. Any failure → `manual`.

Every uncertain path resolves to `manual` deliberately. A download link always
works, so guessing "manual" wrongly costs one extra click, while guessing "auto"
wrongly produces a button that silently does nothing.

**Nothing here hardcodes "macOS cannot update".** It measures the property that
actually decides the outcome, so the day CI signs with a Developer ID this
returns `auto` with no code change. See [desktop-security.md](desktop-security.md)
for why the ad-hoc signature makes it impossible today.

### Configuration (`initAutoUpdater()`)

```
autoDownload         = capability === 'auto'
autoInstallOnAppQuit = capability === 'auto'
Publish: GitHub (bernardokcosta/veyvox)
```

With `external` the function records that state and returns before loading
`electron-updater`.

In `manual` mode nothing is downloaded, so no proxy server is created, Squirrel
is never invoked, and the spurious install error never fires. `purgeUpdaterCache`
also runs once at startup to reclaim archives stranded by earlier versions
(measured at 228 MB on a real macOS install, because the archive is stored
twice). The directory to delete is read from the packaged `app-update.yml`'s
`updaterCacheDirName` rather than reconstructed, and must pass
`isSafeUpdaterCacheDirName` (no separators, no traversal, mandatory `-updater`
suffix) before anything is removed.

### The `update-downloaded` trap

`MacUpdater.doDownloadUpdate()` fires `dispatchUpdateDownloaded()` **inside the
`server.listen` callback**, the moment its local proxy server is up, and *before*
Squirrel has been asked to do anything:

```js
this.server.listen(0, "127.0.0.1", () => {
    this.nativeUpdater.setFeedURL({ ... });
    this.dispatchUpdateDownloaded(event);      // fires here
    if (this.autoInstallOnAppQuit) {
        this.nativeUpdater.checkForUpdates();   // Squirrel fails later
    }
});
```

So on macOS `update-downloaded` means "the archive is on disk", **not** "the
update can be installed". Treating it as the latter is what produced a Restart
button that did nothing. `MacUpdater.quitAndInstall()` then takes a branch that
registers a listener for an event that never fires and returns, with no error and
no exception.

### Status model

One value, replaced wholesale by every event, so a stale `ready` can never
outrank a fresh `failed`:

```typescript
type UpdateStatus =
  | { phase: 'idle' }
  | { phase: 'checking' }
  | { phase: 'available'; version: string }
  | { phase: 'downloading'; version: string; percent: number; bytesPerSecond: number }
  | { phase: 'ready'; version: string }
  | { phase: 'failed'; version: string | null; message: string }
  | { phase: 'up-to-date'; checkedAt: number };

interface UpdateSnapshot {
  capability: UpdateCapability;
  dismissedVersion: string | null;
  status: UpdateStatus;
}
```

`capability` and `dismissedVersion` are ambient facts about the install; `status`
is the event-driven part. They travel together so a dismissed update stays
*visible* in Settings while being *silent* in the toast. Suppressing it in main
would make it unreachable, turning "Later" into "never".

`shouldPromptForUpdate(snapshot)` is the single definition of "interrupt the
user". Both the toast and the native notification call it, so they cannot
disagree about whether the user already said later. It returns false for the
`external` capability, for `idle`, `checking`, `downloading` and `up-to-date`
(progress, not news), for a dismissed version, and for a `failed` that never
learned a version.

### Dismissal

Persisted to `{userData}/update-state.json` as `{ dismissedVersion }`.

It lives in the **main process, not localStorage**, because an available update
is a property of the installed app, not of whichever instance the user happens to
be connected to. Per-origin storage would re-nag anyone who switches instances
and would lose the dismissal when site data is cleared.

Exactly one version is remembered, compared by equality. Dismissing 1.0.4
silences 1.0.4 and nothing else, so 1.0.5 surfaces normally. A corrupt or
truncated file yields "nothing dismissed" rather than throwing at startup.

### Check schedule

| Trigger | Delay |
|---------|-------|
| Initial check | 10 seconds after app ready |
| Periodic check | Every 4 hours |
| Manual check | `check-for-updates` IPC from renderer |

### Event flow (main -> renderer)

| Event | IPC Channel | Payload | Condition |
|-------|------------|---------|-----------|
| Snapshot changed | `update-status-changed` | `UpdateSnapshot` | Every status or dismissal change |
| Update found | `update-available` | `{ version }` | Always (legacy) |
| Download complete | `update-downloaded` | `{ version }` | Always (legacy) |
| Error | `update-error` | `{ message, releaseUrl }` | Only if `updateConfirmed` (legacy) |

The three legacy per-event channels are **kept even though the current client no
longer reads them**. The desktop app and the instance it connects to version
independently: a newer app can be pointed at an older instance still serving a
client that calls `onUpdateDownloaded`, and removing them would throw inside that
client's `useEffect` and take the renderer down. The reverse case is handled on
the web side, where `updateStore.ts` feature-detects `getUpdateStatus` and falls
back to reconstructing a snapshot from the legacy channels.

`download-progress` is wired and drives the `downloading` phase. Pushes are
throttled to whole-percent changes, so at most 101 IPC messages per download.

Check-phase errors are recorded as `{ phase: 'failed', version: null }`, which
keeps them out of the toast while leaving them visible in Settings. Interrupting
someone because a background poll hit a flaky network is noise.

### Install

`install-update` IPC:

- `manual` → opens the releases page because there is no in-place install.
- `external` → does nothing because the package manager owns the entire update
  lifecycle and no in-app action is presented for this capability.
- otherwise → `autoUpdater.quitAndInstall()`, then a **4-second watchdog**. If the
  app is still alive and still `ready` after it, the status flips to `failed`.
  A successful install takes the app down before the timer fires. This is defence
  in depth against the silent no-op recurring on a platform we did not anticipate.

### Notification

Fires on `update-available` in manual mode, and on `update-downloaded` or a failed
install (an `error` after an update was found) in auto mode. It is suppressed when
the window is focused (the in-app toast covers that) and when
`shouldPromptForUpdate` says no.

| Capability | Title | Body | Click |
|---|---|---|---|
| `auto` | Veyvox update ready | Click to restart and install version X. | `quitAndInstall()` |
| `manual` | Veyvox X is available | Click to open the download page. | `shell.openExternal(RELEASES_URL)` |
| `auto`, failed install | Same as `manual` | | |
| `external` | — | No in-app notification; the package manager notifies the user. | — |

Win32 only: `app.setAppUserModelId('io.github.bernardokcosta.backspacefork')` is set early in
startup so Windows attributes notifications to the installed app rather than to `electron.exe`.

### Recovery integration

All `autoUpdater` events update the `RecoveryStateStore`. `UpdateState` gained
**`available-manual`**: an update exists but this build cannot install it. The
recovery surface then offers a versioned "Download Veyvox X" button
(`open-releases` action) instead of "Restart to Install Update", and the tray and
macOS app menus do the same via `updateActionItem`. Without this the recovery
screen, which is the escape hatch for a user whose app will not start, would
present the one button guaranteed not to help them.

`extractErrorCode(err)` in `recovery.ts` extracts the `code` field from
`electron-updater` errors when present (string only); used to populate
`RecoveryState.lastUpdateError.code`.

### Desktop tab in the browser

The Desktop tab is no longer Electron-only. In a browser it renders
`DesktopDownloadPanel` instead of the settings panel: a line on what the desktop
app adds, one primary download for the platform the visitor is on, every other
build of the same release below it, and a link to the releases listing last.

The links are built from the instance version reported by `GET
/api/instance/info`, so a visitor is offered the desktop build that matches the
server they are signed in to. A version that is not a plain `major.minor.patch`
points every link at the releases listing instead, because there is no tag to
download from. The server reads its version verbatim from
`packages/server/package.json`, so a development checkout reports a plain triple
like any other instance and gets real asset links; the case that actually
reaches the fallback is the panel having no version yet, while the instance info
request is in flight or after it failed.

The hazard the fallback does not cover is the window between a version bump
landing and its tag being published. The links then name assets that do not
exist and GitHub answers 404. The "All releases" link at the bottom of the panel
is the recovery, and it is present whatever the version says.

Platform detection reads the user agent client hints first and the user agent
string second (`packages/web/src/platform/desktopDownload.ts`). A client hint
platform the module does not recognise, `Unknown` included, decides nothing and
leaves the answer to the user agent string. Every build is architecture
specific, so when the browser will not report one the panel falls back to the
platform default (x64 on Windows and Linux, Apple Silicon on macOS) and says
so; the tile's picker offers the other one.

Windows is the one platform where the user agent string is not consulted for
the architecture: every browser on Windows on ARM freezes it at `Win64; x64`,
so the token proves nothing there. Only a client hint counts, and anything
else is x64 marked as a guess. The x64 default is load-bearing rather than
merely likely. The x64 installer runs under emulation on Windows on ARM, while
the arm64 installer on an x64 machine has no package to extract, so a wrong
guess has to land on x64.

The secondary list leads with the rest of the detected platform's own builds
(the other installer on Windows; the other-architecture disk image on macOS;
the matching deb, then the other architecture's AppImage and deb, on Linux),
then runs windows, linux, mac over what is left, each platform with the
detected architecture first. A visitor on an unsupported platform gets no
primary offer and the plain windows, linux, mac order. That order is the one
used everywhere a visitor sees a download list: this tab, the README table,
and the Downloads table in every release's notes.

The same wiring is mirrored in the mobile settings hub
(`packages/web/src/components/layout/MobileSettingsScreen.tsx`), which is where
a phone reaches settings: the desktop settings modal is never mounted on a
mobile viewport. See `docs/systems/mobile-ui.md`.

### Release publishing

Flatpak is represented by the standard update-capability abstraction: when the
runtime exposes `FLATPAK_ID`, `getUpdateCapability()` returns `external`.
Updater initialization, checks, prompts, install actions, recovery controls,
and update settings all consume that capability. Flatpak owns application
updates because `/app` is immutable; the manifest also removes `app-update.yml`.
The manifest checks out a pinned source commit, installs dependencies from a
generated offline pnpm store, compiles TypeScript, and has electron-builder
produce an unpacked Linux application inside the SDK. It then installs that
output on the Electron BaseApp and uses `zypak-wrapper` for Chromium sandbox
integration.

The committed Flatpak manifest/offline sources retain their historical upstream
release pin; they are not a published Veyvox 1.17.0 Flathub package. Local builds
generate `flatpak/node-sources.ci.json` from this checkout's lockfile, then use
`flatpak/prepare-ci-manifest.mjs` to replace both the source pin and offline-source
reference in an ignored manifest. See [the local build guide](../../flatpak/README.md).
Main CI validates the SDK references, release pairing and tooling tests; it does
not claim to compile a two-architecture Flatpak package. The upstream-only
automatic metadata writer was removed; optional local metadata tools remain.

`.github/workflows/release.yml` uses four **build-only** runners (mac arm64+x64,
win x64+arm64, Linux x64 and Linux arm64), with `--publish never` and no release
writer token. It assembles/validates one complete candidate, then exercises six
native installed-replacement acceptance legs against the retained prior release.
Only a `v*` tag push can reach `Validate and publish one release`, after all build,
validation, native-capture, installed and Android APK jobs pass. PR/manual runs are build-
and-validation only, not permission to publish.

The single publisher validates the exact tag/commit, inventory, feed digests and
versioned `.github/release-notes/` file, and waits for successful main-branch CI
on that exact commit, before publishing through
`scripts/publish-desktop-release.mjs`. An existing published immutable release is
not a writable staging area. Never repair a release by replacing its assets or
making parallel build jobs publish independently. Desktop publishing does not
start a Flatpak release or publish a container; those are separate contracts.

A release carries 16 desktop assets plus the Android APK
(`Veyvox-<version>-android.apk`). The desktop ones are named
`Veyvox-<version>-<os>-<arch>.<ext>` (`artifactName` in
`electron-builder.yml`, `${os}` being `win`, `mac` or `linux`):

| Asset | Reader |
|-------|--------|
| `-win-x64.exe`, `-win-arm64.exe` (+ `.blockmap`) | Windows users; electron-updater picks by `process.arch` |
| `-linux-x86_64.AppImage`, `-linux-arm64.AppImage` | Linux users; AppImage auto-update, one feed file per architecture |
| `-linux-amd64.deb`, `-linux-arm64.deb` | Linux users |
| `-mac-arm64.dmg`, `-mac-x64.dmg` (+ `.blockmap`) | Mac users; the blockmaps are unused while mac updates are `manual` |
| `latest.yml`, `latest-linux.yml`, `latest-linux-arm64.yml`, `latest-mac.yml` | electron-updater; a `manual` mac still reads `latest-mac.yml` to raise its notice |

The architecture spelling follows electron-builder's per-format convention
(`x86_64` for an AppImage, `amd64` for a deb, `x64` elsewhere). There is no
combined Windows installer (`nsis.buildUniversalInstaller: false`) and no mac
zip: the zip only serves Squirrel.Mac auto-update, which ad-hoc signed builds
cannot use.

GitHub sorts the asset list by name and offers no other order, which puts
Linux first and Windows last. The versioned release notes provide a human-facing
Downloads table, written by hand: the publisher checks the notes' title and that the
release body is unchanged, not the table.
The web client's Desktop tab (`packages/web/src/platform/desktopDownload.ts`) and
release asset validators must remain aligned with `artifactName`. Public asset
names do not authorize changing installed profile/app IDs or retained legacy
update-channel compatibility.


## Recovery Mode

When the renderer fails to load or boot, the main process surfaces a native recovery UI (`resources/recovery.html`) loaded into the existing main window. Recovery is the escape hatch for failure modes that the in-app `ErrorBoundary` cannot catch — pre-render module-init throws, JS bundle/Electron incompatibility, network failures, renderer process crashes, and unrecoverable hangs.

Source files:
- `packages/desktop/src/recovery.ts` — state store, event handlers, action funnel, menu builders
- `packages/desktop/src/instanceUrl.ts` — shared instance-URL helpers (used by main.ts and recovery.ts)
- `packages/desktop/resources/recovery.html` — UI page, vanilla HTML/CSS/JS

### State Model

`RecoveryStateStore` (singleton in `recovery.ts`) owns:

```typescript
interface RecoveryState {
  mode: 'normal' | 'recovery';
  reason: { code: 'load-failed' | 'render-gone' | 'unresponsive' | 'renderer-stalled'; detail: string } | null;
  // 'available-manual': an update exists but this build cannot install it in
  // place, so the surface offers a download rather than a dead Restart button.
  // 'external': a package manager owns updates; no update control is shown.
  updateState: 'idle' | 'checking' | 'downloading' | 'available-manual' | 'external' | 'downloaded' | 'error';
  updateVersion: string | null;
  lastUpdateError: { message: string; code: string | null; at: number } | null;
  lastCheckResult: 'up-to-date' | 'failed' | null;  // transient, 5s decay
}
```

Two flags not in the public state: `inRecoveryMode` (private to the store, guards `loadFile(recovery.html)` re-entry / loop prevention) and `updateConfirmed` (local to `main.ts:initAutoUpdater`, controls whether updater errors get pushed to the renderer).

### Detection Paths

| Mechanism | Catches | Notes |
|-----------|---------|-------|
| `did-fail-load` | Network/HTTP transport failures (DNS, refused, TLS, transport-level) | Filtered by `isMainFrame`; ignores `errorCode === -3` (ERR_ABORTED). A 5xx page counts as loaded and does not fire it; see the next row. |
| `did-navigate` status | A proxy answering 500-599 for an unreachable server | `isServerErrorNavigation`: http(s) only, enters recovery at once as `load-failed`. 4xx is left alone. |
| `render-process-gone` | Renderer process termination | Filtered by reason; `clean-exit` ignored. A renderer lost to `crashed`, `oom`, `killed`, `abnormal-exit` or `memory-eviction` on an http(s) page is reloaded automatically, once per 5 minutes (`shouldReloadGoneRenderer`); a second loss, `launch-failed` and `integrity-failure` enter recovery. |
| `unresponsive` | Main thread blocked >20s after Chromium reports it | 20s grace period; cancelled by `responsive` event. Recovery ends the call, so an overloaded computer gets time to catch up. |
| Boot-completion ping | JS exceptions during boot, module-init throws, broken preload calls — failures the other events don't catch | `rendererReady()` from the web side; main-side timer (20s, packaged builds only, http(s):// URLs only) |

The boot ping is **not a heartbeat** — it is a one-shot per-navigation signal. Web-side call sites:

- `packages/web/src/App.tsx` — `useEffect` with `[]` deps, fires on first commit (semantic: "renderer survived render," not "data loaded")
- `packages/web/src/main.tsx` — `ErrorBoundary.componentDidCatch`, fires when in-app error UI mounts (so the boot timer doesn't override the ErrorBoundary fallback 20s later)

Main-side gating uses a per-navigation `pingReceivedThisNav` flag (reset on `did-navigate`, set in `handleRendererReady`). If the ping arrives BEFORE the timer is armed — the typical SPA case, because `useEffect` runs in a microtask after bundle execution + React render, which is before `window.onload` that `did-finish-load` waits on — `armBootTimer` checks the flag and short-circuits. If the ping arrives AFTER the timer is armed (less-common ordering), it clears the existing timer via `clearBootTimer`. Either path means a healthy renderer never trips false recovery. The `bootArmed` flag retains its role: it ensures a `clearBootTimer` call inside the timeout callback is a no-op if the timer was already disarmed by the ping.

Navigation-aware arming: `did-navigate` (top-level non-same-document) clears any pending timer, resets `pingReceivedThisNav`, and queues a fresh arm for `did-finish-load`. `did-navigate-in-page` (SPA routing) is ignored, so React Router channel switches don't trip the timer.

### In-app error isolation

`packages/web/src/components/ui/ErrorIsolation.tsx` wraps each area of
`AppLayout` (sidebars, main content, right panel, every modal, toast and
always-mounted controller) and the global controllers in `App.tsx`. An exception
unmounts only that area, which is mounted again after 0.25, 1, 5 and then every
30 seconds; the main areas also show a "try again" button meanwhile. The room is
owned by `AppLayout` itself, so the call and a running share survive. An error
outside every area reaches the root `ErrorBoundary` in `main.tsx`, which retries
by itself twice a minute before leaving its screen up. Both report
`runtime-error` diagnostics.

### Windows process priority

`keepWindowsProcessPriority` (`processPriority.ts`) raises Veyvox's processes to
ABOVE_NORMAL at startup and every 15 seconds, because Chromium starts renderers,
audio and capture services throughout the app's life and each begins at normal
priority.

### Recovery UI

`recovery.html` is loaded into the existing `mainWindow` via `loadFile()`. Mirrors `instance-picker.html` drag-region pattern (32px titlebar with `-webkit-app-region: drag`, content container with `no-drag`).

Page reads initial state via `getRecoveryState()` IPC and subscribes to `recovery-state-changed` events for live updates. All button clicks dispatch through a single `recovery-action` IPC channel with strict allowlist validation in main.

| Button | Visible | Enabled |
|--------|---------|---------|
| Reload | always | always |
| Restart to Install Update | `updateState === 'downloaded'` | always when visible |
| Check for Updates | not in `'external'` | not in `'checking'` / `'downloading'` / `'downloaded'` / `'available-manual'` |
| Change Instance | always | always |
| Open Releases Page | `updateState === 'error'` or `'available-manual'` | always when visible |
| Quit Veyvox | always | always |

In `'available-manual'` the Open Releases button relabels to "Download Veyvox
X". Restart to Install is never shown in that state, because the build cannot
install in place.

**Change Instance from recovery is non-destructive.** The saved URL is not cleared when navigating to the picker; see the Instance Picker section above for the full behavior (pre-filled input, Cancel button, header copy update).

Hint text is computed as a function of `(reason.code, updateState)` — see code in `recovery.html`. The `renderer-stalled` text intentionally avoids claiming an update is the cause (slow Pi/cold cache could also trigger it).

`lastCheckResult` provides transient inline feedback ("You're up to date" / "Update check failed") with 5s auto-decay. Without this, the user has no signal that a Check for Updates click ran when the result is no-update.

Cmd/Ctrl+R is wired as a keyboard shortcut for Reload.

### Observability Logging

`recovery.ts` emits structured `console.log` lines on entry and exit so smoke-test scripts can grep stderr without UI introspection:

| Event | Log line |
|-------|----------|
| Recovery entered | `[recovery] entered: <code> — <detail>` |
| Exited via Reload | `[recovery] exited (reload)` |
| Exited via Change Instance | `[recovery] exited (change-instance)` |

The enter log fires after the state update but before the re-entry guard, so repeated entry (reason update with no re-navigation) also logs — useful for diagnostics.

### Loop Prevention / Contained Failure

If `recovery.html` itself fails to load (corrupt resources, packaging bug), `did-fail-load` re-fires inside the recovery context. The `isInRecoveryMode` guard prevents infinite reload loops — `state.reason` updates for display purposes but no second `loadFile()` is issued. User-visible outcome is a blank window with tray-only escape (Quit). This is **contained failure**, not graceful failure: a corrupt `recovery.html` means a corrupt build that requires a fresh install.

### Hidden-Launch Override

When the app is launched with `--hidden` (autostart), `enterRecoveryMode()` always force-shows + focuses the main window. Without this, a silent boot failure during autostart would never surface to the user.

### Force-Kill Fix

The recovery surface's "Restart to Install Update" button — and the native notification's click handler — both call `autoUpdater.quitAndInstall()` **directly**. They do not rely on `autoInstallOnAppQuit`'s on-quit hook.

Why this matters: a user who Task-Manager-kills a broken app never triggers the on-quit hook; the downloaded update sits on disk. On next launch, the app loads the same broken old version. With recovery active, the user lands in recovery → clicks Restart → install applies cleanly via the direct call. The on-quit hook bypass is no longer fatal.

### Inter-Module Wiring

`recovery.ts` cannot import from `main.ts` (would create a cycle). Wiring is contract-based:

| Concern | Mechanism |
|---------|-----------|
| Shared instance URL helpers | Both files import from `instanceUrl.ts` |
| `mainWindow` reference | `recovery.ts` holds its own ref via `setMainWindow(win)` setter; `main.ts` calls on `createWindow()` and `closed` |
| `autoUpdater` reference | `setAutoUpdater(au)` setter on `recovery.ts`; main calls inside `initAutoUpdater()` success path |
| Quit invariant | `main.ts` exports `requestQuit()` (sets `isQuitting + app.quit()`); recovery uses callback registered via `setOnQuitRequested(cb)` |
| Tray + macOS menu | `recovery.ts` exports pure `buildTrayMenuTemplate` / `buildAppMenuTemplate`; subscriber in `main.ts` calls them and applies via `Menu.buildFromTemplate` |
| Boot-stall callback | `setOnBootStall(cb)` on `recovery.ts`; `main.ts` does not need to wire this (recovery.ts wires it to its own `enterRecoveryMode` at module load) |

### Manual Smoke Checklist

Executed before each release. `scripts/smoke-recovery.sh` automates scenarios 2, 4 and 13; its header lists the ones to run by hand.

---

## Notifications

`main.ts:showNotification(title, body, onClick?)` — uses Electron's `Notification` API.

- Checks `Notification.isSupported()` before showing
- `silent: false` (plays system sound)
- Click handler: defaults to show + focus the main window; an optional `onClick` parameter overrides this (used by the update-ready notification to call `autoUpdater.quitAndInstall()` directly)
- **Kept referenced until done** (`notificationRetention.ts`, `NotificationRetainer`): each `Notification` is held in a module-level set from just before `show()` until its first `click`, `close` or `failed`. Without the reference the object can be garbage-collected while the toast is still on screen, and on Windows its click handler then never runs, so clicking a chat toast did nothing (#394). Windows does not promise a `close` (a toast that times out into the Action Center may never send one), so the set is capped at 100: past it the oldest is released. A `failed` event is logged (`[notifications]`).

Chat notifications carry optional `{ channelId, spaceId, userId }` context through
`showNotification(title, body, options?)`. Clicking restores a minimized window,
shows it, and sends `notification-click` back to the originating renderer only
while that window still shows the same origin. `onNotificationClick` returns an unsubscribe
function; the web client feature-detects it for compatibility with older shells.
`NotificationController` validates the signed-in user and current channel
membership before navigating to `/channels/<spaceId or @me>/<channelId>`.
The space comes from `channelToSpaceMap`. Browser notifications use the same
navigation handler and close on click. Mobile navigation also brings the
chat screen to the top when the URL already points at that chat.

Do Not Disturb and the badge: see sounds.md ("Do Not Disturb").

### App badge

`set-badge-count` carries the number described in sounds.md ("App badge"). Only the
main window's page may send it, and anything but a whole number from 0 up counts as 0.
`app.setBadgeCount()` draws it on the macOS dock and on Linux launchers that support
it. Windows has no number there: the taskbar button gets a rose dot
(`badgeOverlay.ts`), with the count as its spoken description. The window does not
flash.

**Win32 attribution:** `app.setAppUserModelId('io.github.bernardokcosta.backspacefork')` set early in startup so Windows attributes notifications to the installed app rather than to `electron.exe`.

---

## Application Menu

### macOS

Full menu bar (`buildAppMenuTemplate` in `recovery.ts`), in the usual macOS order:
- App menu: About, Source code, update items, Change Instance, Hide/Unhide, Quit
- File: Close Window (Cmd+W, `role: 'close'`; goes through the `close` event, so it hides)
- Edit: Undo, Redo, Cut, Copy, Paste, Select All
- View: Enter Full Screen (Ctrl+Cmd+F, `role: 'togglefullscreen'`). Electron disables AppKit's automatic fullscreen item, so it must be explicit.
- Window: Minimize, Zoom, Bring All to Front. The top-level item carries `role: 'window'`, which makes it `NSApp.windowsMenu`. Only that menu receives the system window-management items and their shortcuts (Fill, Center, Move & Resize, halves and quarters, move to another display, the window list). Without the role, keyboard tiling does nothing.

Menu titles come from the desktop catalog (`menu.file`, `menu.edit`, `menu.view`, `menu.window`), using the macOS names for each language (e.g. German `Ablage`/`Darstellung`).

### Windows/Linux

Hidden menu bar (frameless window), but an Edit menu is still registered so keyboard accelerators (Ctrl+C/V/X/Z/A) work.

### Native right-click menu (`nativeContextMenu.ts`)

A browser shows its own menu on a right click the page does not claim; Electron shows nothing unless the app builds it. `main.ts` listens to `webContents` `context-menu` and pops a native `Menu` built by `buildNativeContextMenuTemplate(params, actions, language)`, a pure function tested in Node. It covers every page of the window: the instance, the picker and the recovery page.

| Where the click lands | Items |
|-----------------------|-------|
| Misspelled word in a field | Up to 5 `dictionarySuggestions` (`webContents.replaceMisspelling`), or a disabled "No Spelling Suggestions"; then "Add to Dictionary" (`session.addWordToSpellCheckerDictionary`) |
| Text field (`isEditable`) | Undo, Redo, Cut, Copy, Paste, Select All: Electron roles with localized labels, each enabled from `editFlags` |
| Selected page text, outside a field | Copy |
| `http:`/`https:`/`mailto:` link | Copy Link (`clipboard.writeText`) |
| Loaded image (`mediaType === 'image'`, `hasImageContents`) | Copy Image (`webContents.copyImageAt`) |

The groups are separated by separators, in that order; an empty template opens no menu. Labels are the `context.*` keys of `l10n.ts`, read in the current desktop language at each click. Paste is the native role, so pasting a file or an image reaches the web client's own `paste` handler exactly as Ctrl+V does.

**Division of labour with the web client.** The web client opens its own menus (messages, members, channels, voice tiles…) by cancelling the DOM `contextmenu` event. Chromium then never asks for a native menu and `context-menu` is not emitted, so the two never stack (verified on Electron 43 with real input events). A web wrapper that can contain a text field must let a right click on that field through without `preventDefault`, or the field loses this menu (and the browser's, on the web): `isEditableTarget(e.target)` in `packages/web/src/utils/editableTarget.ts`, used by `Message.tsx` (edit field) and `MobileFolderSheet.tsx` (rename field). In a browser nothing changes: the browser's own menu answers.

---

## Screen Share Integration

The main process intercepts `getDisplayMedia()` via `session.defaultSession.setDisplayMediaRequestHandler()`. Two IPC flows answer it; the renderer's `ScreenShareSetup` (see `voice.md`, "Start flow") decides which by feature-detecting the preload API.

### Preselected flow (current web client)

1. Setup screen opens → renderer calls `getScreenSources()` (`ipcMain.handle('get-screen-sources')`) → main enumerates via `desktopCapturer.getSources({ types: ['screen', 'window'], thumbnailSize: { width: 320, height: 180 }, fetchWindowIcons: true })`, caches the result in `lastScreenSources`, returns the serialized list (id, name, thumbnail data URL, app icon data URL, isScreen flag). Enumeration is gated — see "Who may enumerate" below
2. User clicks a tile → renderer awaits `screen-share-preselect` (`ipcMain.handle`) with `sourceId`, `shareAudio` and `{ forceSdr }` → main stores `pendingScreenSelection` (30 s TTL; an expired one denies the request). With `forceSdr` it first resolves the source and obtains the borderless-capture permission, and the reply says why when that fails
3. Renderer calls `getDisplayMedia()` → handler takes the pending selection (one-shot), resolves the id against the cache (re-enumerating if missing) and calls `callback({ video: source, audio: 'loopback' })` (audio only when `shareAudio`). No prompt round-trip.
4. The stream is previewed in the setup screen and published on "Start stream".
5. Turning System Audio on during a share that has no audio runs steps 2 and 3 again for the same `sourceId` with `shareAudio = true`; the renderer keeps only the new capture's loopback audio track and stops its video (`syncScreenShareAudio`, voice.md "Changing the toggle mid-stream"). The handler re-enumerates to resolve the id, since the caches were dropped after the first request.

### Who may enumerate

`get-screen-sources` hands the renderer a thumbnail of every open window, and the renderer runs the instance's web client — remote code. Before the setup screen existed, that pixel data only ever arrived as the *result* of a `getDisplayMedia()` call, which Chromium gates behind transient activation; an IPC handler has no such gate, so the decision is spelled out in `screenSharePolicy.ts` (`screenEnumerationDecision`) and applied in `main.ts`:

| Condition | Answer |
|-----------|--------|
| Sender is not `mainWindow.webContents` | `[]` |
| The app window is not focused | the last serialized list (no fresh capture) |
| Less than `SCREEN_SOURCES_CACHE_MS` (1 s) since the last enumeration | the last serialized list |
| Otherwise | a fresh `desktopCapturer` scan, cached with its timestamp |

The setup screen enumerates once per open, so no legitimate flow meets the cache window. Both caches (`lastScreenSources`, the NativeImage list used to resolve a preselected id, and `lastServedScreenSources`, the serialized one) are dropped in the display-media handler's `finally`, so thumbnails are not pinned for the life of the process. `get-screen-share-picker-mode` carries the same sender guard and answers `'app'` to anything else.

None of this substitutes for trusting the instance you connect to; it bounds what a hostile or compromised web client can collect silently. See `desktop-security.md`.

### System-picker flow (Wayland)

`get-screen-share-picker-mode` returns `'system'` on Linux when `XDG_SESSION_TYPE=wayland` (or `WAYLAND_DISPLAY` is set and the session is not X11), `'app'` everywhere else (`screenSharePickerMode()` in `screenSharePolicy.ts`, unit-tested there alongside the preselection TTL and the enumeration gate). This reads the session type, which is a guess: under XWayland the capture stack behaves like X11 while the session still reports `wayland`. A wrong guess costs one extra click — the click falls through to the prompted flow, which both sides already support. Under Wayland, `desktopCapturer.getSources()` itself opens the compositor's screencast portal and returns only what the user chose there, so:

1. The renderer never enumerates up front (that would prompt on every open); it shows a "Choose" card and sends `screen-share-audio-preference` with the loopback choice
2. The card's click calls `getDisplayMedia()` → handler enumerates → portal dialog → one source back
3. Handler sees `'system'` mode and exactly one source and calls `callback({ video: source, audio: 'loopback'? })` directly, no `screen-share-sources` round trip
4. Zero sources means the portal was cancelled → request denied → renderer shows "No screen was chosen"

There is no persistent grant: the portal asks per share by design, and one screen or window per share is inherent. The AppImage packaging is unrelated.

### Prompted flow (older web clients, or nothing preselected)

1. Handler invoked with no pending selection → main enumerates sources and sends them via `screen-share-sources` IPC
2. Renderer shows the grid, user selects a source
3. Renderer sends `screen-share-selected` with `sourceId` (or `null` to cancel) and `shareAudio`
4. Main calls `callback({ video: selectedSource, audio: 'loopback' })`

### System audio and Veyvox's own playback

Whether a System Audio share also carries Veyvox's own playback (the voice chat, so viewers hear themselves) is decided by the OS build, and only main can read it. `systemAudioCapability.ts` answers from `process.platform` and `process.getSystemVersion()`; the rule and its Chromium sources are stated once in `voice.md` ("System Audio Loopback"). The renderer asks through `getSystemAudioCapability()` (IPC `get-system-audio-capability`) and words the note under the System Audio switch from the answer. The method is optional: a renderer on an older desktop build gets no answer and keeps the generic per-platform note, so no existing `window.backspace` method changed.

The prompted flow stays because the desktop app loads whatever web client its instance serves: an older instance still calls `getDisplayMedia()` first, and a newer instance on an older desktop build lacks `getScreenSources` and falls back to this path (`preselectScreenSource` / `getScreenSources` are optional in `electron.d.ts` for that reason).

On Linux with PipeWire the main process builds the system-audio capture itself so that Veyvox is not in it (`systemAudio.ts`, `startSystemAudio()` / `stopSystemAudio()`; mechanism in `voice.md`, "Linux system-audio source"). `get-system-audio-capability` returns `excluded` while that source is available, but only to a web client that passes `true` (`getSystemAudioCapability(true)`, sent by a client that has the `startSystemAudio` / `stopSystemAudio` bridge and opens the source itself). A web client from before the source passes nothing, keeps Chromium's loopback, and gets the OS answer (`included` on Linux); main does not load the module for it. A new web client on a desktop build without the argument gets the OS answer as well, which is right because that build has no source. `@vencord/venmic` is an `optionalDependency` of this package (Linux only; its prebuilt `.node` files are covered by `asarUnpack: **/*.node`; its build tool `cmake-js` is removed by a `pnpm.overrides` entry, see `security-scanning.md`).

No sources (0 results) typically means Screen Recording permission not granted on macOS.

For full screen share configuration (resolution, bitrate, codec), see `voice.md`.

---

## Cache Clearing

On every app launch (`app.whenReady`), the main process purges stale caches:

```typescript
await session.defaultSession.clearStorageData({ storages: ['serviceworkers'] });
await session.defaultSession.clearCache();
```

This ensures the renderer always loads fresh code after updates.

---

## GTK Version Override

On Linux, Electron 36+ defaults to GTK 4 on GNOME, which crashes if GTK 2/3 libraries are loaded in the same process (common with uiohook-napi). The app forces GTK 3:

```typescript
app.commandLine.appendSwitch('gtk-version', '3');
```

---

## IPC Handler Registry

Most handlers are registered in `main.ts:registerIpcHandlers()`, which also calls
`registerInstanceUrlIpc` (`instanceUrl.ts`) and `registerSdrCaptureIpc`
(`sdrCapture.ts`). The language channels (`registerLanguageIpc`) and the activity,
media and game ones are registered in `app.whenReady()`.

### Fire-and-Forget (`ipcMain.on`)

| Channel | Direction | Payload | Action |
|---------|-----------|---------|--------|
| `show-notification` | R->M | `{ title, body, options?: { channelId?, spaceId?, userId? } }` | Show native notification with optional chat target |
| `set-badge-count` | R->M | `number` | Set the app badge; main window only |
| `minimize-window` | R->M | — | Minimize window |
| `maximize-window` | R->M | — | Toggle maximize/unmaximize |
| `close-window` | R->M | — | Close (hides to tray) |
| `install-update` | R->M | — | `quitAndInstall()` on auto-capable builds, opens the releases page on `manual`, does nothing on `external`. 4s watchdog flips the status to `failed` if the app is still running |
| `check-for-updates` | R->M | — | `autoUpdater.checkForUpdates()`; nothing on `external` |
| `dismiss-update` | R->M | `{ version }` | Persists the dismissal and re-pushes the snapshot |
| `open-release-page` | R->M | — | `shell.openExternal(RELEASES_URL)` |
| `screen-share-selected` | R->M | `sourceId, shareAudio?` | `null` clears the pending preselection and the SDR grant. A source id is consumed by the `ipcMain.once` of the prompted display-media flow |
| `screen-share-audio-preference` | R->M | `boolean` | Whether the next system-picker capture carries loopback audio |
| `set-language` | R->M | `string` | Stores the language mode in `language.json` and relabels the menus |
| `keybind-portal-retry` | R->M | — | Requests a new GlobalShortcuts session |
| `renderer-ready` | R->M | — | Boot-completion ping; disarms boot timer |
| `recovery-action` | R->M | `RecoveryAction` enum | Recovery page button dispatcher (allowlist-validated) |

### Request/Response (`ipcMain.handle`)

| Channel | Direction | Returns | Action |
|---------|-----------|---------|--------|
| `get-instance-url` | R->M | `string \| null` | Load saved instance URL |
| `set-instance-url` | R->M | `void` | Save URL, navigate window to it |
| `clear-instance-url` | R->M | `void` | Delete saved URL, load picker |
| `get-app-version` | R->M | `string` | `app.getVersion()` |
| `get-auto-launch-settings` | R->M | `{ openAtLogin, startMinimized }` | Merge OS state with saved prefs |
| `set-auto-launch-settings` | R->M | `{ openAtLogin, startMinimized }` | Save + apply to OS |
| `get-current-activity` | R->M | `Activity \| null` | First activity of `get-current-activities` |
| `get-current-activities` | R->M | `Activity[]` | Detected games, then the playing media |
| `get-media-setup-hint` | R->M | `string \| null` | `netease-smtc` when NetEase Cloud Music needs setup before its media session can be read (Windows) |
| `get-activity-settings` / `set-activity-settings` | R->M | `{ enablePreemption }` / `void` | `activity-settings.json` |
| `list-running-programs` | R->M | `{ label, process }[]` | Programs a manual game can follow |
| `get-unknown-wine-programs` | R->M | `{ label, process }[]` | Running Wine programs no detected game owns |
| `set-manual-game-bindings` / `set-manual-game-binding` | R->M | `void` | Replaces the manual game bindings (list / single) |
| `list-known-games` | R->M | `string[]` | Game names for the manual-game picker: the dictionary's games plus every Steam, Flatpak, GOG, Heroic, Bottles and Lutris game installed here (deduplicated without regard to case, sorted, at most 5000) |
| `get-game-icon` | R->M | `{ data, mime } \| null` | Icon for a game name (base64). Waits for a lookup in flight and starts one for a name nothing warmed, so a hand-typed game gets its icon too |
| `keybinds-sync` | R->M | `boolean` | `keybindManager.updateKeybinds()`; answers whether the native hook is running |
| `keybind-portal-status` | R->M | `KeybindPortalStatus \| null` | Wayland portal state and assignments; `null` elsewhere |
| `check-accessibility` | R->M | `boolean` | macOS accessibility permission check |
| `get-recovery-state` | R->M | `RecoveryState` | Recovery page reads initial state on mount |
| `get-update-status` | R->M | `UpdateSnapshot` | Renderer reads the current snapshot on mount |
| `is-sandboxed` | R->M | `boolean` | Detect package sandbox restrictions independently of update capability |
| `get-system-languages` | R->M | `string[]` | Preferred OS UI languages |
| `get-screen-sources` | R->M | `ElectronScreenSource[]` | Screens and windows with thumbnails; see "Who may enumerate" |
| `get-screen-share-picker-mode` | R->M | `'app' \| 'system'` | Whether the OS picks the source |
| `screen-share-preselect` | R->M | `{ ok: true } \| { ok: false, reason }` | Arms the source for the next `getDisplayMedia()` |
| `system-audio-start` / `system-audio-stop` | R->M | `{ ok, label? , reason? }` / `void` | Linux system-audio source |
| `get-sdr-capture-capability`, `sdr-capture-start`, `-configure`, `-stop`, `-transport-error` | R->M | capability, `{ sessionId }`, `void` | Windows SDR capture session (`sdrCapture.ts`); the last is sent by preload itself |
| `get-system-audio-capability` | R->M | `'excluded' \| 'included' \| 'unavailable' \| 'unknown'` | Whether a System Audio share on this OS build carries Veyvox's own playback: `ownAudioInSystemAudio(process.platform, process.getSystemVersion())` (`systemAudioCapability.ts`), or `excluded` when the argument is exactly `true` and the Linux system-audio source is available (`withSystemAudioSource()` in `systemAudio.ts`). Same sender guard as the screen-share handlers; anything else gets `'unknown'` |

### Main -> Renderer Events

| Channel | Payload | Trigger |
|---------|---------|---------|
| `window-focus-changed` | `boolean` | Window focus/blur |
| `notification-click` | `{ channelId?, spaceId?, userId? }` | A chat notification was clicked |
| `deep-link` | `string` (URL) | `veyvox://` or `backspace://` activation, always sent in the `backspace://` form |
| `update-available` | `{ version }` | electron-updater |
| `update-downloaded` | `{ version }` | electron-updater |
| `update-error` | `{ message, releaseUrl }` | electron-updater (only after confirmed update) |
| `screen-share-sources` | `ElectronScreenSource[]` | Display media handler |
| `activity-detected` | `Activity \| null` | The first activity of the list below, for web clients that predate it |
| `activities-detected` | `Activity[]` | Every detected game plus the playing media, sent on any change |
| `media-setup-hint` | `string` | The hint above, when it is first detected |
| `sdr-capture-ended` | `{ sessionId, reason }` | An SDR capture session ended |
| `keybind-action` | `{ actionId, pressed }` | KeybindManager match |
| `accessibility-status` | `{ trusted }` | macOS accessibility check result |
| `keybind-hook-error` | `{ message }` | uIOhook start failure |
| `keybind-portal-status` | `KeybindPortalStatus` | Wayland portal state or assignments changed |
| `open-internal-route` | `string` (path) | In-instance `/join/` interception: renderer navigates to `path` instead of opening externally |
| `recovery-state-changed` | `RecoveryState` | Store subscriber, mode-gated to `mode === 'recovery'` |
| `update-status-changed` | `UpdateSnapshot` | Every status or dismissal change |

---

## Preload Bridge (`window.veyvox`)

The preload script exposes one API object via `contextBridge.exposeInMainWorld`, as `window.veyvox` and as the legacy `window.backspace`. TypeScript declarations are in `packages/web/src/platform/electron.d.ts`.

Web code reads it through `getElectronAPI()` and detects it with `isElectron()` (both in `platform.ts`).

### API Surface

| Method / Property | Type | Direction | Notes |
|-------------------|------|-----------|-------|
| `platform` | `NodeJS.Platform` | read | `process.platform` value |
| `minimize()` | fire | R->M | |
| `maximize()` | fire | R->M | Toggles maximize |
| `close()` | fire | R->M | Hides to tray |
| `showNotification(title, body, options?)` | fire | R->M | `options` names the chat a click opens |
| `onNotificationClick(cb)` | listen | M->R | Returns cleanup function. Optional |
| `setBadgeCount(count)` | fire | R->M | |
| `onUpdateAvailable(cb)` | listen | M->R | |
| `onUpdateDownloaded(cb)` | listen | M->R | |
| `onUpdateError(cb)` | listen | M->R | |
| `installUpdate()` | fire | R->M | |
| `checkForUpdates()` | fire | R->M | |
| `getVersion()` | invoke | R->M | Returns `Promise<string>` |
| `isSandboxed()` | invoke | R->M | Returns `Promise<boolean>`. Optional |
| `setLanguage(language)` | fire | R->M | Optional |
| `getSystemLanguages()` | invoke | R->M | Returns `Promise<readonly string[]>`. Optional |
| `onWindowFocusChange(cb)` | listen | M->R | |
| `onDeepLink(cb)` | listen | M->R | Returns cleanup function; older shells return nothing |
| `onScreenShareSources(cb)` | listen | M->R | |
| `selectScreenSource(id, audio?)` | fire | R->M | |
| `getScreenSources()` | invoke | R->M | Optional |
| `preselectScreenSource(id, audio?, { forceSdr }?)` | invoke | R->M | Optional. Awaited before `getDisplayMedia()` |
| `getScreenSharePickerMode()` | invoke | R->M | Returns `Promise<'app' \| 'system'>`. Optional |
| `setScreenShareAudioPreference(audio)` | fire | R->M | Optional |
| `getSdrCaptureCapability()`, `startSdrCapture(c)`, `configureSdrCapture(id, c)`, `stopSdrCapture(id)` | invoke | R->M | Windows SDR capture. Optional |
| `onSdrCaptureEnded(cb)` | listen | M->R | Returns cleanup function. Optional |
| `getSystemAudioCapability(usesAppSource?)` | invoke | R->M | Optional (older builds lack it, and builds before the Linux source ignore the argument). `usesAppSource` is `true` from a web client that opens the Linux system-audio source itself. Returns `Promise<'excluded' \| 'included' \| 'unavailable' \| 'unknown'>`; see "System audio and Veyvox's own playback" |
| `startSystemAudio()` | invoke | R->M | Optional. Linux: routes every other app's playback into a virtual source. Returns `Promise<{ ok: true, label } \| { ok: false, reason }>`; the renderer opens the device named `label` as a microphone |
| `stopSystemAudio()` | invoke | R->M | Optional. Unlinks the virtual source; idempotent |
| `getInstanceUrl()` | invoke | R->M | Returns `Promise<string \| null>` |
| `setInstanceUrl(url)` | invoke | R->M | Returns `Promise<void>` |
| `clearInstanceUrl()` | invoke | R->M | Returns `Promise<void>` |
| `getAutoLaunchSettings()` | invoke | R->M | |
| `setAutoLaunchSettings(s)` | invoke | R->M | |
| `onActivityDetected(cb)` | listen | M->R | Returns cleanup function `() => void` |
| `getCurrentActivity()` | invoke | R->M | Returns `Promise<Activity \| null>` (the first activity) |
| `getUnknownWinePrograms()` | invoke | R->M | Running Wine programs of the last scan that no detected game owns (not its process, not its folder), up to 20. Optional in `electron.d.ts` |
| `listRunningPrograms()` | invoke | R->M | `Promise<{ label, process }[]>`: the player's own non-system programs. Optional in `electron.d.ts` |
| `setManualGameBindings(list)` | invoke | R->M | `{ name, process }[]` (at most 50, deduplicated by program): the programs the player's manual games follow, validated by `parseManualBinding`, held in memory. Optional in `electron.d.ts` |
| `setManualGameBinding(b)` | invoke | R->M | `{ name, process } \| null`: one binding, for web clients that predate the list. Optional likewise |
| `onActivitiesDetected(cb)` | listen | M->R | List channel; returns cleanup function. Optional in `electron.d.ts`: older desktops lack it |
| `getCurrentActivities()` | invoke | R->M | Returns `Promise<Activity[]>`. Optional likewise |
| `listKnownGames()` | invoke | R->M | Returns `Promise<string[]>`. Optional likewise |
| `getGameIcon(name)` | invoke | R->M | Returns `Promise<{ data, mime } \| null>`. Optional likewise |
| `getActivitySettings()` / `setActivitySettings(s)` | invoke | R->M | `{ enablePreemption }`. Optional likewise |
| `getMediaSetupHint()` | invoke | R->M | Returns `Promise<string \| null>`. Optional likewise |
| `onMediaSetupHint(cb)` | listen | M->R | Returns cleanup function. Optional likewise |
| `syncKeybinds(keybinds)` | invoke | R->M | Returns `Promise<boolean>`: whether the native hook runs. Older shells send and return nothing |
| `getKeybindPortalStatus()` | invoke | R->M | Returns `Promise<KeybindPortalStatus \| null>`. Optional |
| `onKeybindPortalStatus(cb)` | listen | M->R | Returns cleanup function. Optional |
| `retryKeybindPortal()` | fire | R->M | Optional |
| `onKeybindAction(cb)` | listen | M->R | Returns cleanup function |
| `onAccessibilityStatus(cb)` | listen | M->R | Returns cleanup function |
| `onKeybindHookError(cb)` | listen | M->R | Returns cleanup function |
| `checkAccessibility()` | invoke | R->M | Returns `Promise<boolean>` |
| `onOpenInternalRoute(cb)` | listen | M->R | Returns cleanup function; `cb` receives a path string to navigate in-app |
| `rendererReady()` | fire | R->M | Boot-completion ping; semantic: "renderer survived render" |
| `getRecoveryState()` | invoke | R->M | Returns `Promise<RecoveryState>` |
| `onRecoveryStateChanged(cb)` | listen | M->R | Returns cleanup function; recovery.html subscribes |
| `recoveryAction(action)` | fire | R->M | Single channel for all recovery button clicks |
| `getUpdateStatus()` | invoke | R->M | Returns `Promise<UpdateSnapshot>`. Optional: absent on pre-1.0.5 apps |
| `onUpdateStatusChanged(cb)` | listen | M->R | Returns cleanup function. Optional |
| `dismissUpdate(version)` | fire | R->M | Optional |
| `openReleasePage()` | fire | R->M | Optional |

The four update-snapshot methods are declared **optional** in
`electron.d.ts`. A client served by a newer instance can be running inside an
older desktop app that does not expose them, so every call site feature-detects.
`updateStore.ts` falls back to the legacy per-event channels when they are absent.

Direction legend: **fire** = `ipcRenderer.send` (no response), **invoke** = `ipcRenderer.invoke` (returns Promise), **listen** = `ipcRenderer.on` (event subscription).

---

## Activity Detection

### Overview

Detects running games/applications by polling the OS process list every 15 seconds and matching process names (and, on Linux, command lines) against a game dictionary.

On Linux the poll walks `/proc` directly — no subprocess, no lossy `ps` parsing:
- `/proc/<pid>/exe` symlink → full executable name with case preserved (native programs and AppImage mounts). For a Wine/Proton process this is the Wine *loader* (`wine64-preloader`), never the game, so a Wine process also gets `winExes`, the Windows programs it may run (`deriveWindowsExes`): every `<name>.exe` in its command line read as one string (a Windows path with spaces may arrive as one argv token or several; Proton's `steam.exe Game.exe` shim yields `Game.exe`) and its kernel-truncated `comm`. Wine plumbing every prefix runs (`start.exe`, `explorer.exe`, `services.exe`, `svchost.exe`, crash handlers, ...) is never a candidate. A process counts as Wine when its loader is `wine*` (not `wineserver`) or its command line starts with a Windows path; a native program with `foo.exe` among its arguments does not. Bottles, Heroic, Lutris, Sleepy Launcher and plain `wine` all run games this way, so every `.exe` name in the dictionary matches under any of them
- `/proc/<pid>/cmdline` → NUL-separated argv, joined with spaces and matched against `cmdlinePatterns`
- `/proc/<pid>/comm` → last-resort name, kernel-truncated to 15 characters

Windows and macOS keep the `tasklist` / `ps` commands; Linux also falls back to `ps` if the `/proc` walk itself throws.

### Game Dictionary

Two formats supported:

```typescript
// Legacy bare array (version 0)
GameEntry[]

// Versioned object
{ version: number; games: GameEntry[] }
```

```typescript
interface GameEntry {
  id: string;        // unique identifier, e.g. "cs2"
  name: string;      // display name, e.g. "Counter-Strike 2"
  processes: string[]; // executable names, e.g. ["cs2.exe", "cs2"]; may be empty when cmdlinePatterns carries the matching
  cmdlinePatterns?: string[]; // substrings matched against the process command line (case-insensitive)
  type?: string;     // "playing" | "listening" | "watching" | "streaming" (default: "playing")
}
```

`cmdlinePatterns` lets one entry cover every launcher variant of a game whose actual process is a bare interpreter. Minecraft is the canonical case: on Linux it is always a `java` process, so the entry matches `net.minecraft.client.main.main` (vanilla), Fabric/Quilt `KnotClient`, `--launchTarget forgeclient|neoforgeclient` (Neo)Forge, legacy `FMLEntityWrapper`-era launchers, and the Prism/MultiMC entrypoint classes — launcher-agnostically, without ever matching bare `java` (which would false-positive on Minecraft servers and Java IDEs).

A separate `minecraft-launcher` entry (official launcher, Prism, MultiMC, GDLauncher, ATLauncher) is ordered **after** the game entry so a running game always wins over its launcher.

### Dictionary Loading Strategy

1. **Startup** (`startActivityDetection`): Read both the cache (`{userData}/games-cache.json`) and the bundled seed (`resources/games.json`), load whichever has the **higher version**, and promote a winning seed into the cache. (Earlier builds let any valid cache shadow the seed, so dictionary updates shipped with new builds never reached existing installs.)
2. **Background sync** (`syncDictionary`): Fire-and-forget async fetch from GitHub after startup

### Remote Sync (`syncDictionary()`)

**Remote URL:** `https://raw.githubusercontent.com/bernardokcosta/veyvox/master/packages/desktop/resources/games.json`

```
Step 1: Determine best local version (cache vs seed, whichever has higher version)
Step 2: Fetch remote with conditional request (ETag)
Step 3: If remote version > local version → atomic write to cache, save ETag, hot-swap
```

**ETag-based conditional fetching:**
- ETag stored at `{userData}/games-cache-etag.txt`
- Sent as `If-None-Match` header; 304 response = no update needed
- Follows single redirects (301/302, common for GitHub raw)
- 10-second timeout

**Atomic file writes** (`atomicWrite()`): Writes to `{path}.tmp` then `fs.renameSync()` into place. Prevents corrupt cache on crash.

**Hot-swap:** the remote update replaces `gameEntries` in memory without resetting the detected activities, so detection state survives dictionary updates.

### Process Polling

**Interval:** 15 seconds (`POLL_INTERVAL_MS`). First poll runs immediately on start.

**Guard:** `isPolling` flag prevents overlapping polls while a previous scan is still in flight.

**Error handling:** First command failure (ps/tasklist path) logs a warning and stops detection entirely (`stopActivityDetection()`). The `hasErrored` flag prevents repeated log spam. The Linux `/proc` walk is crash-guarded and degrades to the `ps` path instead of stopping detection.

### Platform Process Sources

| Platform | Source | Notes |
|----------|--------|-------|
| Linux | `/proc` walk | exe symlink → cmdline → comm; exe readlink failures (EACCES on other users' processes) fall through to the next source |
| macOS | `ps -c -A -o comm` | One process name per line (header: `COMM`) |
| Windows | `tasklist /fo csv /nh` | CSV: `"ImageName","PID",...` |
| Linux fallback | `ps -A -o comm` | Only if the `/proc` walk throws |

Max buffer for command output: 1MB. Command-based names are lowercased into a `Set<string>`; `/proc`-sourced names keep their case and are compared case-insensitively at match time.

### Matching Algorithm (`findMatchingGame`)

A running process matches a dictionary entry when any of these hold:

1. **Name match (case-insensitive):** the process name, or for a Wine process any of its `winExes`, equals one of `entry.processes`
2. **comm truncation:** the dictionary name is longer than 15 characters, the process name is exactly 15 characters, and the dictionary name starts with it — because the kernel stores `comm` in a 16-byte buffer (`minecraft-launcher` → `minecraft-launc`)
3. **Command-line pattern:** any of `entry.cmdlinePatterns` appears (case-insensitive) in the space-joined argv

The OBS and Streamlabs entries match only while OBS is streaming (`isObsStreaming`, read from its latest log).

Every running game is reported, up to five (`detectActivitiesWithInfo`, `MAX_DETECTED_GAMES`): the player's manual bindings, which claim their processes, then dictionary matches in dictionary order — which is also the order shown, the first being the primary activity — then the games the source detectors resolve. A game found twice (several processes, or a store plus the dictionary) is listed once under the dictionary's name: a source match is skipped when its process was already claimed or its name equals (ignoring case and punctuation) one already listed. A launcher (`isLauncherGame`: "launcher" in the name or id, `playing` type) is hidden as soon as a real game runs and shown alone otherwise. Other types (watching, listening, streaming) never hide anything and are never hidden.

### Local Game Sources (Steam, Flatpak, GOG, Heroic, Bottles, Lutris)

The dictionary only knows curated titles. Four source detectors extend detection to **any installed game** of their provider, consulted after the dictionary and in registration order:

| Source | Data read | Match | Module |
|--------|-----------|-------|--------|
| Steam | `libraryfolders.vdf` (every library, any disk) + `appmanifest_*.acf` (name, installdir, StateFlags bit 4 = fully installed) | The launch command of Steam's supervising `reaper` process (`reaper SteamLaunch AppId=<id> -- …`), which names the app id for every game Steam starts, native or Proton; else the running exe path under `<lib>/steamapps/common/<installdir>/` (native games: a Proton game's own process is a Wine binary inside the Proton directory, so its exe path says nothing about the game). Steam's own tool apps (`Steam Linux Runtime *`, `Proton *`, `Steamworks Common Redistributables`; told apart by name or install directory, the manifest has no flag) are never indexed — their processes run whenever Steam does and used to become the activity. `compatdata` prefixes rejected | `steamGames.ts` |
| Flatpak | exported `.desktop` (`Game` category required) + `…/flatpak/app/<id>/<arch>/<branch>/active/files/` | running exe path under the app's `active/files` dir; launcher apps (Steam, Lutris, Bottles, Heroic, itch, Prism) excluded so they don't shadow their games | `flatpakGames.ts` |
| GOG | `~/GOG Games/<dir>/` + `goggame-*.info` (display name, dir-name fallback) | exe path under the game dir (case-insensitive — info and filesystem disagree on case), with a command-line fallback for `start.sh` wrappers | `gogGames.ts` |
| Heroic, Bottles, Lutris | Heroic: Epic `legendaryConfig/legendary/installed.json`, GOG `gog_store/installed.json` (+ `library.json` titles, the install's `goggame-*.info` play task), Amazon `nile_config/nile/installed.json` (+ library cache), sideloaded `sideload_apps/library.json`, in `~/.config/heroic` and the Flatpak config dir. Bottles: `External_Programs` of every `bottle.yml` (native and Flatpak data dir), its `icons/` image. Lutris: `~/.config/lutris/games/<slug>-<id>.yml` (`game.exe` / `working_dir`; the name is the config's `name:`, else the slug in title case), `lutris_<slug>.png` from the hicolor icon dirs | A Wine process by the Windows program it runs (`winExes`) and, where the launcher names the game's folder, by running from it (`cwd`) or naming it on its command line; Bottles names no host folder, so a program name alone matches. A native process by living under the folder | `launcherGames.ts` (`parseSimpleYaml` reads the few block mappings needed; every file is read defensively, an unknown layout yields no games) |

Properties common to all sources:

- **Priority:** manual bindings, then the dictionary (curated names and types win), then sources in order — a Steam install of a dictionary-listed game reports the dictionary entry.
- **Caching:** each provider's index caches for 60 seconds, so the 15s poll reuses it and installs/uninstalls show up within a minute.
- **Roots:** Steam roots are realpath-deduplicated across `~/.steam/steam`, the native data dir, the Flatpak sandbox and the snap layout; Flatpak covers user and system installs.
- **Linux-first:** the sources light up where the metadata exists (Linux). On Windows/macOS detection is dictionary-only.

Detection flows through `detectActivitiesWithInfo` (`detectActivity` returns its first game for older callers): manual bindings come first, then the dictionary, then the source detectors above (in registration order) for anything installed but not curated. The state machine semantics are unchanged:

4. **Game detected (new or changed):** Build the `Activity` with `timestamps.start = Date.now()` and refresh the effective activities. Every game keeps its own start time while it runs (`nextScanActivities` returns the previous object for a game still running)
5. **Same game still running:** No-op (no IPC sent)
6. **Game exited (was detected, now gone):** Drop it from the scan layer and refresh — emits only if the effective list (IPC push merged into scan) actually changed. An IPC push replaces the scanned game of the same name in place, or leads the list when no scanned game has that name (`mergeActivities`)
7. **No game (and none before):** No-op

### Activity Object

```typescript
interface Activity {
  type: string;       // from GameEntry.type / IPC push, default "playing"
  name: string;       // game name, or the IPC push's resolved name
  details?: string;   // from IPC pushes (osu!lazer's current map)
  state?: string;     // from IPC pushes (menu / spectating state)
  timestamps?: { start?: number; end?: number };  // absolute ms; end enables the web countdown
  assets?: { largeImage?: string; largeText?: string; smallImage?: string; smallText?: string };
  playback?: { positionMs: number; durationMs?: number };  // media only; independent of either device's clock
}
```

### Playing media (`mediaDetector/`)

`startMediaDetection()` follows the media session of the OS (macOS, Windows SMTC, Linux MPRIS) and yields one `listening` or `watching` activity while something plays. `buildEffectiveActivities()` in `main.ts` appends it to the detected games and drops scanned entries of those two types, so a player that is merely open is not an activity. The IPC channels carry this combined list.

### Lifecycle

- **Start:** `startActivityDetection(callback)` — called from `app.whenReady()`, followed by `startMediaDetection()` and `startRichPresenceIpcServer({ onActivity: applyIpcActivity })`
- **Stop:** `stopActivityDetection()` + `stopRichPresenceIpcServer()` + `stopMediaDetection()` — called from `before-quit`
- **Query:** `get-current-activities` returns the combined list, `get-current-activity` its first entry
- **Overlay:** `applyIpcActivity(push | null)` — applies an IPC push immediately (map switches are visible within a second, not on the next poll); a null push falls back to the scan-detected game

---

## Rich Presence IPC Server (activity push)

`richPresenceIpc.ts` speaks the local IPC protocol games use for rich presence, so games that push rich activity (osu!lazer with its current map and menu state) can be surfaced directly instead of only being detected by process name.

### Protocol

- Frames: `[i32 LE opcode][i32 LE length][JSON payload]`; opcodes 0 HANDSHAKE, 1 FRAME, 2 CLOSE, 3 PING, 4 PONG
- Handshake payload `{v, client_id}`; the raw-JSON (unframed) handshake some client libraries send is accepted too — including multiple messages glued into one segment, split by a brace scanner
- Commands ride in FRAME payloads `{cmd, args, nonce}`: `SET_ACTIVITY` (applied), `SUBSCRIBE`/`UNSUBSCRIBE` (ACKed, no join/spectate events are ever dispatched), anything else gets an error ACK and keeps the connection
- `PING` answers `PONG` with the same payload; a client `CLOSE` ends the connection

### Sockets and coexistence

- All ten protocol socket slots are bound, one `net.Server` per path, across `XDG_RUNTIME_DIR` and the TMPDIR chain (named pipes on Windows); sockets are `chmod 600`
- Slots answering a probe belong to a live server (usually the first-party desktop client) and are left untouched; socket files left by crashed servers are probed (`ECONNREFUSED`) and reclaimed; non-socket files are never deleted
- With that client already running, a connecting game may land in either server — the same behavior as running two copies of it

### Push semantics

- `SET_ACTIVITY` payloads are normalized: strings clamped to the shared activity limits by codepoints, `timestamps` converted to absolute ms (the protocol sends unix seconds; values below 1e12 are multiplied by 1000), and art references reduced to http(s) URLs (length-clamped). The protocol's asset keys are dropped rather than resolved: they only resolve through Discord's CDN, which this server never contacts. Game icons come from the player's own machine instead (`gameIcons.ts`: Steam's library cache, Flatpak's exported hicolor icons, GOG's `support/icon.png`, an AppImage mount's `.DirIcon`, `.desktop` entries and their theme icons, and for Wine programs the icon resource of the running `.exe` via `peIcon.ts`), extracted on detection and handed to the renderer, which uploads them to the user's own instance and attaches the instance URL to the activity (see activity-presence.md, "Game icons")
- `buttons`, `party` and `secrets` are never read, let alone relayed
- The live connection is the source of truth: a push is kept whatever pid it reports (AppImage wrappers and pids from another namespace report pids that are dead or unknown here). A game that exits is dropped by the disconnect grace when its socket closes
- A 2.5s disconnect grace absorbs client reconnects (Lachee's auto-reconnect); a monotonic sequence number makes the last push win across connections
- Name resolution for unnamed pushes: the push's own name → the dictionary via the pushing pid (`resolveIpcGameName`: read `/proc/<pid>`, match like a scan) → a small known-client map (osu!lazer) → "Unknown game"

### Overlay

The effective activity is `applyIpcActivity`'s overlay while a push is live, otherwise the scan-detected game (see Activity Detection → Lifecycle). Emissions fire only when the effective activity actually changed, and a scan-game exit that happens under an active overlay is not lost: clearing the overlay afterwards yields no activity rather than a ghost.

---

## Global Keybind Manager

### Overview

Windows, macOS and Linux X11 capture global keyboard and mouse events via
`uiohook-napi`. Linux Wayland sessions (including an XWayland app window inside
Wayland) instead use the desktop's `org.freedesktop.portal.GlobalShortcuts`
interface. An X11 hook cannot observe input to other native Wayland clients.

### Wayland portal

`globalShortcutsPortal.ts` uses a dedicated session-bus connection, registers the
desktop-file identity `io.github.bernardokcosta.backspacefork` through the host Registry
when outside Flatpak, and creates a GlobalShortcuts session. Older portals
without the optional Registry remain supported. Flatpak supplies its own identity;
no additional bus permissions or unrestricted input-device access are requested.

The desktop is the sole source of truth for Wayland assignments. The application
registers a stable catalogue of all six voice actions, without preferred triggers
or dependence on browser/X11 keybind storage. After successful registration, every startup creates a session and
calls BindShortcuts so the desktop can restore its saved assignments. Registration
is not gated on ListShortcuts: some backends return an empty list before binding
the new session. First launch stays idle until Settings → Keybinds requests registration.
Successful registration is remembered in `userData/global-shortcuts.json`; only
the registration flag is stored, never shortcut assignments. Existing installs
without this flag need to open Keybinds once to save it.
After cancellation or failure, the explicit retry button can register a new session.

On Wayland the settings panel has no local recorder, edit or delete controls.
It directs users to the system's Veyvox shortcut settings and shows a read-only
list of actual assignments. Closing a session unregisters its runtime listeners;
it does **not** delete the desktop's persistent shortcut configuration. Change or
remove those assignments in the desktop settings instead.

Bindings require system consent and a portal backend implementing GlobalShortcuts.
`Activated` and `Deactivated` both reach the renderer so push-to-talk works while
unfocused. Electron's press-only `globalShortcut` callback is insufficient here.
Only signals from the resolved portal owner and current session are accepted.
Repeated activations are suppressed; stop, revoked bindings, session closure,
portal restart and transport errors release held actions. Portal failure exposes
a manual retry in settings (no prompt loop). Local bindings are disabled on
Wayland even when the portal is unavailable, so a removed system assignment cannot
unexpectedly continue to work through a stale local binding.

One portal session lasts for the app run; local edits, empty configuration and
renderer unmount do not recreate it. BindShortcuts is called at most once per
session. Request responses are subscribed before method calls to handle early
replies; method and consent waits are bounded and cancelled on shutdown.

Optional preload methods `getKeybindPortalStatus`, `onKeybindPortalStatus` and
`retryKeybindPortal` report idle/pending/ready/unavailable plus actual assignments.
ShortcutsChanged triggers a full ListShortcuts refresh instead of treating the
possibly partial signal as the whole configuration. Window focus and reading
status also refresh the list, covering changes made in system settings. Removed
or reassigned held actions are released. PTT mode follows the system's active PTT
assignment, not local storage; unchanged status refreshes do not re-mute a held PTT.
Portal events bypass the legacy 100 ms duplicate filter. The browser/non-Wayland
fallback releases its own held actions on window blur and cleanup.

The MIT-licensed `dbus-next` dependency provides D-Bus message transport without a
helper executable. Its optional obsolete `usocket` native addon is excluded (no
file-descriptor transfer is needed), and `xml2js` is overridden to a patched
version. The normal filesystem session socket works through Node's built-in net
transport; legacy abstract sockets requiring the optional addon report the portal
as unavailable.

### Native Keycode to DOM Code Mapping

uIOhook reports hardware scan codes. The web UI stores keybinds as djb2 hashes of DOM `KeyboardEvent.code` strings. The `UIOHOOK_TO_DOM_CODE` lookup table bridges the two.

**Mapped key ranges:**

| Category | Examples |
|----------|---------|
| Letters | A-Z (keycodes 16-50) |
| Digits | 0-9 (keycodes 2-11) |
| Function keys | F1-F24 (keycodes 59-107) |
| Modifiers | ControlLeft/Right, AltLeft/Right, ShiftLeft/Right, MetaLeft/Right |
| Special | Backspace, Tab, Enter, CapsLock, Escape, Space |
| Navigation | PageUp/Down, Home, End, Arrows, Insert, Delete |
| Punctuation | Semicolon, Equal, Comma, Minus, Period, Slash, Backquote, Brackets, Backslash, Quote |
| Numpad | Numpad0-9, NumpadMultiply/Add/Subtract/Decimal/Divide |
| Locks | NumLock, ScrollLock, PrintScreen |

### djb2 Hash Function

```typescript
function djb2(code: string): number {
  let hash = 5381;
  for (let i = 0; i < code.length; i++) {
    hash = ((hash << 5) + hash + code.charCodeAt(i)) | 0;
  }
  return hash >>> 0;
}
```

This hash is used identically in:
- `keybindManager.ts:djb2()` — main process, matching against native events
- `useKeybinds.ts:browserCodeToUiohook()` — renderer, web fallback path
- `KeybindsPanel.tsx:codeToNumeric()` — renderer, recording keybinds in settings UI

The pre-computed `UIOHOOK_TO_HASH` map converts uIOhook keycodes directly to djb2 hashes at module load time.

### KeybindConfig

```typescript
interface KeybindConfig {
  actionId: string;      // e.g. "toggleMute", "pushToTalk"
  keys: number[];        // djb2 hashes of DOM code strings
  mouseButton?: number;  // uIOhook mouse button index (3=middle, 4=back, 5=forward)
}
```

### KeybindManager Class

**State:**
- `keybinds: KeybindConfig[]` — current bindings synced from renderer
- `pressedKeys: Set<number>` — currently held keys (djb2 hashes)
- `activeActions: Set<string>` — actions whose keybind is currently satisfied
- `window: BrowserWindow | null` — target for IPC sends
- `started: boolean` — whether uIOhook is running

### Lifecycle

1. **`updateKeybinds(keybinds)`** — called when renderer syncs new bindings via `keybinds-sync` IPC
   - Replaces stored keybinds
   - Releases any active actions whose binding was removed
   - Auto-starts uIOhook if keybinds exist and hook not running
   - Auto-stops uIOhook if keybinds list becomes empty
   - On Wayland none of this applies: it only sends the portal status again

2. **`start()`** — registers uIOhook event listeners and calls `uIOhook.start()`
   - On macOS: checks `systemPreferences.isTrustedAccessibilityClient(true)` first (the `true` parameter triggers the OS permission prompt)
   - If not trusted: sends `accessibility-status` event to renderer and returns without starting
   - On start failure: sends `keybind-hook-error` to renderer

3. **`stop()`** — releases all active actions, clears state, removes listeners, calls `uIOhook.stop()`
   - Called from `app.on('before-quit')`

### Event Processing

**Key down (`onKeyDown`):**
1. Convert uIOhook keycode to djb2 hash via `UIOHOOK_TO_HASH`
2. Add hash to `pressedKeys`
3. `evaluateKeybinds()`: for each keybind (no mouseButton, not already active), check if all `keys` are in `pressedKeys` → if yes, activate and send `pressed: true`

**Key up (`onKeyUp`):**
1. Convert keycode to hash, remove from `pressedKeys`
2. `checkReleases()`: for each active action (no mouseButton), check if any required key is no longer pressed → if so, deactivate and send `pressed: false`

**Mouse down (`onMouseDown`):**
1. Ignore buttons 1 (left) and 2 (right) — only extra buttons (3+) are bindable
2. `evaluateKeybindsWithMouse(button)`: for keybinds matching this mouseButton that aren't already active, check modifier keys → activate

**Mouse up (`onMouseUp`):**
1. Ignore buttons 1 and 2
2. `checkMouseReleases(button)`: deactivate actions bound to this mouse button

### IPC Output

All matched actions sent to renderer as: `keybind-action { actionId: string, pressed: boolean }`

This is critical for **push-to-talk**: the `pressed: true` unmutes, `pressed: false` re-mutes. Toggle actions (mute, deafen, camera, etc.) only trigger on `pressed: true`.

### macOS Accessibility Permission

uIOhook requires Accessibility permission on macOS to capture global input events.

| Method | `prompt` param | Effect |
|--------|---------------|--------|
| `start()` → `isTrustedAccessibilityClient(true)` | true | Checks + shows OS permission dialog if not trusted |
| `checkAccessibility()` → `isTrustedAccessibilityClient(false)` | false | Checks without prompting |

On non-macOS platforms, `checkAccessibility()` always returns `true`.

---

## Keybind System (Web Side)

### Keybind Store (`keybindStore.ts`)

Persisted via Zustand `persist` middleware to `localStorage` key `backspace-keybinds` (version 1).

```typescript
interface Keybind {
  actionId: string;
  keys: number[];          // djb2 hashes, sorted ascending
  mouseButton?: number;    // 3=middle, 4=back, 5=forward
  displayLabel: string;    // human-readable, captured at record time
}
```

**Blacklisted mouse buttons:** 1 (left), 2 (right) — `setKeybind()` silently ignores these.

**Conflict detection:** `findConflict(keys, mouseButton?, excludeActionId?)` checks for exact key+mouse match against existing bindings.

### Bindable Actions

| Action ID | Label | Type |
|-----------|-------|------|
| `toggleMute` | Toggle Mute | toggle |
| `toggleDeafen` | Toggle Deafen | toggle |
| `pushToTalk` | Push to Talk | hold |
| `toggleCamera` | Toggle Camera | toggle |
| `toggleScreenShare` | Toggle Screen Share | toggle |
| `disconnect` | Disconnect | toggle |

### useKeybinds Hook

Three parallel systems:

**1. PTT Lifecycle** — When `pushToTalk` keybind exists and user is in voice: activates PTT mode (`pttActive: true`), force-mutes the user. Not in the space's AFK channel. Deactivates when keybind removed or user leaves voice. On Wayland the portal's `pushToTalk` assignment decides instead of the stored keybind.

**2. Electron IPC Bridge** — Active when `isElectron()`:
- Syncs keybind config to main process via `syncKeybinds()`, an empty list included
- Subscribes to `onKeybindAction()` for matched events from uIOhook or the portal
- On unmount, syncs an empty list and unsubscribes

**3. Web Fallback** — Active on web and Electron while keybinds exist, except on Wayland (a portal status is present):
- Capture-phase `keydown`/`keyup`/`mousedown`/`mouseup` listeners on `window`
- Converts `KeyboardEvent.code` to djb2 hash via inline `browserCodeToUiohook()`
- Same evaluation logic as KeybindManager (track pressed keys, match keybinds, detect releases)
- **Input suppression:** Skips single character keys (no modifiers) when an input/textarea/contentEditable is focused
- **Mouse button mapping:** Browser button index -> uIOhook: `{ 1: 3, 3: 4, 4: 5 }` (middle, back, forward)

**Deduplication:** `dispatchKeybindAction()` uses a 100ms cooldown per `actionId:pressed` pair to prevent double-firing when both the native hook and web fallback trigger simultaneously (common when the Electron window is focused). Portal events bypass it.

### Action Dispatch (`dispatchKeybindAction()`)

Only dispatches when user is in a voice channel (`currentVoiceChannelId` exists). Presses are ignored while focus is inside `[data-keybind-capture]` (the shortcut recorder); releases still run.

Checks space mute/deafen enforcement state before dispatching mute/deafen actions (see `voice.md` for voice moderation details).

| Action | Trigger | Behavior |
|--------|---------|----------|
| `toggleMute` | `pressed: true` | `toggleMuteFromControl()` (respects space enforcement) |
| `toggleDeafen` | `pressed: true` | `toggleDeafenFromControl()` |
| `toggleCamera` | `pressed: true` | `handleCameraAction()` |
| `toggleScreenShare` | `pressed: true` | `handleScreenShareAction()` |
| `disconnect` | `pressed: true` | `handleDisconnectAction()` |
| `pushToTalk` | `pressed: true/false` | `setMuted(!pressed)` + `broadcastVoiceStatus()`; ignored in the AFK channel |

Toggle actions only fire on `pressed: true`. Push-to-talk fires on both press (unmute) and release (mute).

---

## Build System

### electron-builder Configuration (`electron-builder.yml`)

```yaml
appId: io.github.bernardokcosta.backspacefork
productName: Veyvox
executableName: Backspace Fork
artifactName: "Veyvox-${version}-${os}-${arch}.${ext}"
directories:
  output: dist-electron
```

### Build Targets

| Platform | Formats |
|----------|---------|
| macOS | dmg (no zip: Squirrel.Mac auto-update needs a Developer ID first) |
| Windows | nsis, one installer per architecture (allows custom install dir) |
| Linux | AppImage, deb |

### Build Commands

| Command | Description |
|---------|-------------|
| `pnpm build` | TypeScript compile + electron-builder (current platform) |
| `pnpm build:all` | Cross-platform: `--mac --win --linux --arm64 --x64` |
| `pnpm dev` | Compile TypeScript + launch Electron |

### Native Module Handling

**Dependency:** `uiohook-napi` (native N-API addon for global input hooks)

**Rebuild:** `electron-rebuild -f -w uiohook-napi` runs on `postinstall` to compile for the build machine's Electron ABI. `uiohook-napi` is the only native module this rebuild touches. The two others ship prebuilt: the optional `@vencord/venmic` (Linux) and the Windows SDR addon, copied through `extraResources`. `better-sqlite3` belongs to `packages/server` and never enters the packaged app, so an Electron ABI mismatch cannot reach it.

`@electron/rebuild` 4 is ESM-only and requires Node >=22.12.0. The repository's stricter supported ranges now follow jsdom 31: `^22.22.2 || ^24.15.0 || >=26.0.0`; CI/`.nvmrc`/Docker remain Node 24. Historically the rebuild CLI was measured on 20.19.5, but that does not make Node 20 supported. The `postinstall` still ends in `|| node -e "console.warn(...)"`, so a rebuild failure warns rather than breaking server/web installation. Packaging retains `prebuilds/` and `npmRebuild: false`.

**ASAR unpacking:** All `.node` files are unpacked from the ASAR archive (`asarUnpack: "**/*.node"`). Native modules cannot load from inside ASAR.

**Build exclusions:** Host-compiled artifacts are excluded from the ASAR to prevent them from shadowing platform-correct prebuilts:
```yaml
- "!**/node_modules/uiohook-napi/build/**"
- "!**/node_modules/uiohook-napi/build.bak/**"
- "!**/node_modules/uiohook-napi/bin/**"
```

`npmRebuild: false` — electron-builder's built-in rebuild is disabled; the `postinstall` script handles it.

### afterPack Hook (CRITICAL)

**File:** `scripts/afterPack.js`

**Problem:** `electron-rebuild` (postinstall) compiles `uiohook-napi` for the BUILD machine (e.g., macOS arm64), placing the binary in `build/Release/`. The `node-gyp-build` loader checks `build/Release/` BEFORE `prebuilds/{platform}/`. Without cleanup, cross-platform builds (e.g., building Windows packages on macOS) would ship the macOS binary, causing immediate crashes on the target platform.

**Solution:** electron-builder allows one `afterPack` hook, so this file runs five jobs, in this order:

1. **Native module cleanup:** deletes `build/`, `build.bak/` and `bin/` from the unpacked `uiohook-napi`, and the `prebuilds/{platform}-{arch}/` directories of other platforms (~1-2MB per build).
2. **SDR payload check (Windows only):** `verify-sdr-capture-package.mjs`, see "Windows SDR capture".
3. **Helper names (macOS only):** aligns the helper bundles with the retained `CFBundleName`.
4. **Electron fuses:** see [desktop-security.md](desktop-security.md).
5. **Ad-hoc sign (macOS only):** delegates to `scripts/macSign.js`. Must run last: signing seals the bundle, so it has to follow every file mutation above.

**Path resolution:** On macOS, resources live inside `{productFilename}.app/Contents/Resources/`; on Windows/Linux, under `resources/`. The hook resolves the correct path via `context.electronPlatformName`.

**WARNING:** Removing or disabling this hook will cause Windows and Linux builds to crash on launch.

### macOS Ad-hoc Signing (CRITICAL)

**File:** `scripts/macSign.js`

**Problem:** electron-builder only signs when it can resolve a signing identity. With no Developer ID available, `MacPackager.sign()` bails out before signing at all (`findIdentity()` → `null` → `reportError()` → `return false`), leaving the bundle with only the linker-generated ad-hoc signatures baked into the prebuilt Electron binaries. Packaging then invalidates those: it renames the executable, rewrites `Info.plist`, injects `app.asar`, and deletes files from `Contents/Resources`.

The result is not merely unsigned, it is **invalid** — `codesign --verify` reports `code has no resources but signature indicates they must be present`, and there is no `Contents/_CodeSignature` at all. macOS reports an invalid signature as *"Backspace.app is damaged and can't be opened. You should move it to the Trash."* That is a dead end: unlike the unnotarized-app warning, it offers no "Open Anyway" path. Every macOS user of v1.0.0 hit this (issue #38).

**Solution:** Re-seal the bundle with an ad-hoc signature in `afterPack`:

1. Sign every Mach-O under `Contents/Resources` (`.node`, `.dylib`). `codesign --deep` only reaches the standard nested-code locations, so native modules unpacked to `app.asar.unpacked` are otherwise sealed as plain resources and never signed.
2. `codesign --force --deep --sign -` the bundle. `--deep` is discouraged for distribution signing because it applies one entitlement set to every nested binary; ad-hoc signatures carry no entitlements, so that does not apply here.
3. `codesign --verify --deep --strict` immediately, so a bad bundle fails the build **before** electron-builder packages and publishes it. `.github/workflows/release.yml` re-checks the final bundle as a backstop.

**Why `afterPack` and not `afterSign`:** electron-builder skips the `afterSign` hook entirely when no signing occurred (`didSign === false`), which is precisely this build's situation.

**No-op conditions:** skips when `CSC_LINK` or `CSC_NAME` is set, so a real Developer ID identity takes over cleanly, and warns (rather than failing) on non-macOS hosts, which cannot run `codesign`.

**WARNING:** Removing this hook makes macOS builds refuse to launch entirely.

### Icon Generation

Desktop, web and Android brand assets are generated by `scripts/gen-icons.mjs` from two supplied PNG masters in `assets/brand/`. Run `pnpm gen-icons` after artwork changes and commit the diff. The generator uses `sharp`, `png-to-ico` (multi-size `.ico`) and `png2icons` (`.icns`), and never writes to the masters. Output is byte-stable for a given lockfile.

**Sources:**
- `veyvox-app-icon.png`: the boxed app tile, with its black outer corners made transparent. Drives the outputs where the OS shows one launchable icon: `packages/desktop/build/` (`icons/`, `icon.ico`, `icon.png`, `icon.icns`), and `icon-192.png`, `icon-512.png`, `logo.png` and `apple-touch-icon.png` on the web. The macOS files keep the artwork at 824/1024 of the canvas; the Apple touch icon is opaque.
- `veyvox-symbol.png`: the standalone V, cropped to its alpha bounds. Drives the lavender (`#7c6cf6`) favicons and Windows/Linux tray icons, the black macOS tray template, the white `logo-mark.png`, the coloured `symbol.png`, the maskable icon (mark over a `#2a2740`-to-`#12101d` gradient) and the Android launcher drawables.

In development on macOS, `main.ts` sets the Dock icon from `build/icon.png` at runtime; packaged builds carry theirs in the bundle.

See `scripts/gen-icons.README.md` for the full output matrix, the cleanup rules and the version-bump caveat (sharp / png-to-ico / png2icons upgrades change encoder output, requiring a follow-up regen+commit).

### Auto-Update Publishing

```yaml
publish:
  - provider: github
    owner: bernardokcosta
    repo: veyvox
```

GitHub releases are the update source. The `electron-updater` library handles checking, downloading, and applying updates.

---

## Persisted Files (userData)

### userData Folder Location

The runtime userData folder is named `Backspace Fork` on every platform:

| Platform | Path |
|---|---|
| macOS | `~/Library/Application Support/Backspace Fork/` |
| Linux | `~/.config/Backspace Fork/` |
| Windows | `%APPDATA%\Backspace Fork\` |

The packaged `package.json` is named `@backspace/desktop`, which Electron would turn into a nested folder. `initializeUserData()` (`userDataMigration.ts`) calls `app.setName('Backspace Fork')` before any `app.getPath('userData')` consumer runs. The public product name (`productName: Veyvox`) does not affect it: the folder also holds the identity encrypted data depends on.

### One-Time Migration

Older builds wrote to `<appData>/@backspace/desktop/`. When that folder exists and `<appData>/Backspace Fork/` is missing or empty, `migrateUserData()` moves it there and removes the empty `@backspace/` parent. A populated `Backspace Fork` folder wins and nothing is merged. Across devices the profile is copied to a staging folder, promoted once complete, and the original is kept. A failure ends the start with `app.exit(1)` instead of opening an empty profile.

### Files

| File | Content | Purpose |
|------|---------|---------|
| `instance-url.json` | `{ url: string }` | Saved instance URL |
| `window-state.json` | `WindowState` | Window position, size, maximize state |
| `auto-launch.json` | `AutoLaunchSettings` | Open at login + start minimized prefs |
| `update-state.json` | `{ dismissedVersion }` | The update version the user waved away. Belongs to the app, not to an instance |
| `games-cache.json` | `VersionedDictionary` | Cached remote game dictionary |
| `games-cache-etag.txt` | ETag string | For conditional HTTP requests |
| `language.json` | `{ language }` | Language mode, so native text is right before the renderer loads |
| `global-shortcuts.json` | `{ registered: true }` | Wayland shortcuts were registered once |
| `activity-settings.json` | `{ enablePreemption }` | Activity settings |

---

## App Lifecycle Summary

### Startup Sequence (`app.whenReady()`)

1. Set the Edit-only application menu (Windows/Linux)
2. Clear service worker cache + HTTP cache
3. Register `setDisplayMediaRequestHandler` for screen share
4. `registerIpcHandlers()`
5. `setOnQuitRequested(requestQuit)`, so recovery's Quit button uses the same `isQuitting + app.quit()` pattern as the tray
6. Create main window (with state restoration)
   - After the BrowserWindow is constructed, `setMainWindow(mainWindow)` and `attachRecoveryHandlers(mainWindow)` are called. The `closed` event handler calls `setMainWindow(null)`.
7. Create tray icon and set the About panel
8. Wire recovery store subscriber (rebuilds tray + macOS menu on every state change; pushes `recovery-state-changed` to renderer when in recovery mode)
9. Register the language IPC; labels are refreshed on window focus and system resume
10. Resolve the update capability, then initialize the auto-updater (10s delayed
    first check). An `external` capability, including Flatpak, records that state
    without loading `electron-updater`.
11. Start activity detection (immediate first poll, 15s interval, background
    remote sync), media detection and the rich presence server, and register
    their IPC. Flatpak uses the same platform-dependent behavior as global
    keybinds instead of applying a contradictory package-wide disable.
12. Linux: refresh the owned autostart entry when its path is stale (see Startup Re-Apply)
13. Start the `prevent-app-suspension` blocker and `keepWindowsProcessPriority`
14. Check for deep link in launch args

### Shutdown Sequence (`before-quit`)

1. Release the suspension blocker and stop raising process priority
2. Unlink the Linux system-audio source and end SDR capture
3. Set `isQuitting = true` (allows window close to proceed)
4. Stop activity detection, the rich presence server and media detection
5. Stop keybind manager (release active actions, stop uIOhook or the portal session)
6. Send the renderer empty activity events
