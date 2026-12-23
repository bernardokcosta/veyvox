# Desktop Security (Electron Hardening)

Source files:
- `packages/desktop/src/main.ts` — `BrowserWindow` webPreferences, `will-navigate` deny handler, `setWindowOpenHandler`
- `packages/desktop/src/navigationPolicy.ts` — pure `will-navigate` allow/deny decision logic (unit-tested)
- `packages/desktop/scripts/afterPack.js` — native-module cleanup/target validation, macOS helper-name alignment, then Electron fuse-flipping and (on macOS) final ad-hoc signing, in that order (electron-builder's single `afterPack` hook)
- `packages/desktop/scripts/macSign.js` — macOS helper-layout alignment/verification and ad-hoc `codesign` fallback; signing stays last and stands aside when a real signing identity is configured
- `packages/desktop/electron-builder.yml` — build config; `asarUnpack`, `afterPack` wiring
- `.github/workflows/release.yml` — release build matrix; sets `CSC_IDENTITY_AUTO_DISCOVERY: "false"` for every platform, which stops electron-builder from searching the runner's keychain for a signing identity. That disables identity *discovery*, which is not the same as not signing at all: macOS bundles are still ad-hoc signed by `macSign.js`, while Windows and Linux artifacts ship unsigned. The workflow also re-checks the final macOS `.app` with `codesign --verify --deep --strict` after the build.

---

## webPreferences posture

Profile initialization fails closed before normal startup when the existing
fork profile cannot be inspected or safely migrated. Only `ENOENT` is absence;
permission errors or non-directory profile paths cannot trigger a fresh profile.
Cross-device copies are staged and atomically promoted without deleting their
source. The public name does not authorize importing the official upstream app's
profile or changing the legacy runtime encryption identity.

`main.ts`'s `createWindow()` constructs the single `BrowserWindow` with:

| Setting | Value | Effect |
|---|---|---|
| `contextIsolation` | `true` | Renderer JS runs in an isolated context from the preload script's privileged APIs; the renderer cannot reach into `window.backspace`'s implementation or Node internals directly. |
| `nodeIntegration` | `false` | The renderer has no direct access to Node.js globals (`require`, `process`, `fs`, ...). |
| `sandbox` | `true` | The renderer process runs inside Electron's OS-level sandbox (Chromium's sandbox), matching Chrome's own security model for untrusted web content. |

The renderer loads the selected server's web app, including arbitrary chat
content and embeds. It is untrusted; privileged operations use the narrow
contextBridge API, never direct Node/Electron access. Removing peer navigation
trust does not weaken isolation or grant another server credentials.

## Read-only system language bridge

Veyvox's bridge alias changes only the exposed name. `window.veyvox` and the
legacy `window.backspace` share the same privileged implementation and existing
named IPC channels; neither exposes Node or generic IPC. Renderer consumers use
the canonical-first platform resolver and retain old-shell capability checks.
Dual-scheme deep links are bounded to validated join/channel routes before main
dispatch; a protocol rename cannot grant arbitrary external/file navigation.

`languageIpc.ts` exposes only the named `get-system-languages` getter and validates
the existing `set-language` mode. Main checks both sender webContents and senderFrame
against the current live main window/main frame before reading OS data or writing
preference state. Foreign windows/subframes and destroyed owners are denied. The
getter returns only preferred UI-language tag strings, never paths, Electron
events, machine identifiers or a general-purpose IPC function. The optional
preload operation permits older shells to degrade to browser language detection.
No sandbox/contextIsolation/nodeIntegration, navigation policy or permission gate
was weakened. Native HTML's language query is checked against own catalog entries.

## Instance-selection IPC boundary

The existing instance getter/setter/clear channels use the live main-window and
main-frame sender guard before profile I/O. Only the bundled picker HTML can
persist a replacement server; a remote page must use the existing Change Instance
action to open that picker. Child frames, foreign windows and destroyed owners
cannot read, replace or clear the preference. Selection accepts only parsed
HTTP(S) URLs without embedded credentials or control characters, preserving local
development servers and explicit ports. Saved unsafe values are ignored without
deleting their bytes. Persistence failure prevents replacement navigation.

`instanceUrl.test.ts` covers these refusals and first-run/cancel/change behavior
with mocked Electron/profile I/O. It does not prove installed native navigation;
that remains part of the platform installed-upgrade acceptance gate.

## Electron fuses

Three fuses are flipped on every packaged build (`RunAsNode`, `EnableNodeCliInspectArguments`, `OnlyLoadAppFromAsar`), via `@electron/fuses`' `flipFuses()` called from `scripts/afterPack.js` (electron-builder's single `afterPack` hook). This is *not* done via electron-builder's top-level `electronFuses:` config key.

The reason changed with electron-builder 26. Under `^25.1.8` the key did not exist: grepping the installed `app-builder-lib` for fuse-related code returned zero hits, and `app-builder-lib@25.1.8`'s dependencies do not include `@electron/fuses` at all. Under `^26.18.0` the key does exist. `app-builder-lib@26.18.0` declares `@electron/fuses@^1.8.0` as a dependency, `configuration.d.ts` declares `readonly electronFuses?: FuseOptionsV1 | null`, and `platformPackager.js` reads it in `doAddElectronFuses()`.

The hand-rolled hook stays anyway, for a reason specific to this pipeline. `platformPackager.js` calls `doAddElectronFuses()` *after* `emitAfterPack()` and immediately before signing, with the comment "the fuses MUST be flipped right before signing". Here `afterPack.js` is also where `macSign.js` ad-hoc seals the macOS bundle, so electron-builder's own flip would rewrite the Electron binary after that seal and invalidate it. Moving to the config key therefore means dropping the ad-hoc signing out of `afterPack` as well, or setting `resetAdHocDarwinSignature`, which reseals only the one binary and not the nested Mach-O files under `Contents/Resources`. That is a release-pipeline change and has to be verified on all six shipped artifacts from the four release runners, not on one local `--dir` build. Note that when `electronFuses:` is absent from the config, `doAddElectronFuses()` returns immediately, so electron-builder 26 does nothing to the fuse wire and there is no conflict with the hook.

Path resolution in `afterPack.js` matches electron-builder 26's own `addElectronFuses()`: Linux takes the executable name from the packager (`executableName`), mac and Windows take `appInfo.productFilename`.

| Fuse | State | Why |
|---|---|---|
| `RunAsNode` | Disabled | Prevents `ELECTRON_RUN_AS_NODE=1 "./Backspace Fork"` (or an equivalent env var) from turning the packaged binary into an arbitrary Node.js code execution vector. This codebase never sets that env var or calls `process.fork()` on itself, so disabling it has no functional impact. |
| `EnableNodeCliInspectArguments` | Disabled | Prevents `--inspect`/`--inspect-brk` from attaching a debugger to a running instance, which would otherwise let a local attacker read/write the main process's memory and call any Electron/Node API it has access to. |
| `OnlyLoadAppFromAsar` | Enabled | Electron will only load application code from `app.asar`, refusing to load from a sibling unpacked directory an attacker could plant. Compatible with the existing `asarUnpack: **/*.node` config: that setting unpacks native `.node` addons only, which are loaded via Node's own `dlopen`, not Electron's asar-aware app-code loader — `OnlyLoadAppFromAsar` does not affect them. |

Inspect a packaged build's fuse states with:
```bash
pnpm --filter @veyvox/desktop exec electron-fuses read --app "/path/to/Backspace Fork.app"
```

`@electron/fuses` is on the `^2.1.3` line. It was held at `^1.8.0` while `release.yml`'s desktop `build` job ran on Node 20: `2.0.0` made the package ESM-only and declared `engines: >=22.12.0`, and `afterPack.js` is CommonJS, so a plain `require()` of it resolves only on Node `>=20.19`/`>=22.12`. Two things moved to lift that:

- `afterPack.js` loads the package with `await import('@electron/fuses')` rather than `require()`. `flipElectronFuses()` was already `async`, and a dynamic import is the one form that works from CommonJS on every Node version, so the hook no longer depends on the `require(esm)` backport being present.
- The desktop `build` job runs on Node 24, matching `.nvmrc`, CI and the `org.freedesktop.Sdk.Extension.node24` SDK the Flatpak build already packages this same app with. That satisfies the package's own `engines` floor instead of working around it.

This is the *build* Node only. The shipped app runs on the Node that Electron bundles, which none of this touches.

The `flipFuses`/`FuseVersion`/`FuseV1Options` API is unchanged across the major, and so is the `read` CLI's `<Fuse> is <State>` output that `release.yml`'s verification step parses. `2.1.3` also carries a fix specific to how this hook calls it — `pathToFuseFile` now only treats a real `.app` bundle path as a bundle (electron/fuses#123), which is the darwin path `flipElectronFuses()` builds.

## Retained macOS helper identity

Electron 45 resolves helper bundles/executables using `CFBundleName`, not
`CFBundleDisplayName` or the main executable name. electron-builder 26 derives
helper filenames from `sanitizedProductName`, even when `executableName` is
retained. Mixing public Veyvox with internal `Backspace Fork` therefore produces
a signed but unlaunchable bundle (`Unable to find helper app`, native SIGTRAP).
Before flipping fuses or signing, the existing hook aligns only helper bundle
paths, executable filenames and their `CFBundleExecutable` fields with the actual
retained `CFBundleName`. It preserves helper bundle identifiers, display names,
binary bytes and the main bundle/profile identity. All collisions/inconsistencies
are checked before the first rename; failure aborts packaging rather than merging
or overwriting a destination. Signing still seals the final layout, without new
entitlements, certificates, trust bypasses or fuse changes. Both the package
verifier and the actual installed gate check the required helper layout before
launch. A valid signature alone is not sufficient evidence of a usable bundle.

The name/layout tests include the actual pinned builder's `createMacApp` with
unexecuted fixture files, demonstrating the mismatch and repair on any host.
Only native macOS installed acceptance proves the real process launches.

## Asar integrity — what's NOT enabled, and why

`@electron/fuses` also offers `EnableEmbeddedAsarIntegrityValidation`, which makes Electron hash-check `app.asar`'s header against a value embedded in the packaged app (on macOS, in `Info.plist` under an `ElectronAsarIntegrity` key) before loading it. **This fuse is intentionally NOT enabled.**

Why:
- Flipping it is not sufficient on its own. The correct hash must also be *computed and injected* into `Info.plist`. electron-builder does automate that part, and did so under 25.1.8 as well: `app-builder-lib`'s `asar/integrity.js` hashes each `.asar` header and `electron/electronMac.js` writes the result to `appPlist.ElectronAsarIntegrity`. Read back out of a 26.15.3 `--dir` build, `Contents/Info.plist` carries `ElectronAsarIntegrity` with a SHA256 header hash for `Resources/app.asar`. So the earlier note here that the injection step was missing was wrong. What has not been established is that the packaged app still launches with the fuse on, given `asarUnpack` and the ad-hoc re-sign in `afterPack.js`, and the next bullet is why getting that wrong is expensive.
- If the fuse is enabled without the matching hash being present/correct, Electron **fails closed**: the app refuses to launch entirely. Given this codebase's release pipeline has no Developer ID signing (see below), shipping a broken launch path was judged a worse outcome than the marginal protection this fuse adds today.
- **Even if wired up correctly, its protection is limited without Developer ID signing.** The hash lives in `Info.plist`, which is itself just a file inside the `.app` bundle — an attacker capable of modifying `app.asar` on disk is equally capable of recomputing the hash and rewriting `Info.plist` to match. macOS bundles *are* code-signed today, but only ad-hoc (`codesign --sign -`, see `scripts/macSign.js`), and an ad-hoc signature requires no identity to produce: after tampering, an attacker simply re-runs `codesign --force --sign - --deep` over the bundle and the result verifies exactly as well as the original did. That is why an ad-hoc signature buys no tamper-evidence. Only a signature an attacker cannot forge — one made with a Developer ID certificate they do not hold — makes the OS's own verification detect *any* modification, including to `Info.plist`. Asar integrity validation is meant to complement code signing, not substitute for it.

**Follow-up (gated on Developer ID signing, see below):** once macOS Developer ID signing is in place, revisit adding `EnableEmbeddedAsarIntegrityValidation` with correct `Info.plist` hash injection in `afterPack.js`, and re-verify the packaged app still launches before shipping it.

## `will-navigate` deny handler

`main.ts` attaches a `will-navigate` listener to the main window's `webContents` (see `createWindow()`, right after the existing `setWindowOpenHandler`). Its decision logic lives in `navigationPolicy.ts`'s `isNavigationAllowed()`, which is unit-tested independently of Electron.

**Mechanism:** Electron's `will-navigate` event fires only for page/user-initiated top-level navigation — a clicked link, a `window.location` assignment from renderer JS, a meta-refresh. It does **not** fire for main-process-initiated `webContents.loadURL()` / `loadFile()` / `back()` / `forward()` calls. This app's three legitimate top-level navigation paths are all main-process calls:
- The initial instance load (`BACKSPACE_URL` env var or a saved instance URL) — `loadURL()`.
- The `file://` instance picker (no saved/env instance) — `loadFile()`.
- Selected-server replacement from the bundled picker (`set-instance-url`) and returning to it (`clear-instance-url`) — guarded main-frame IPC followed by `loadURL()`/`loadFile()`.

None of these reaches `will-navigate`, so privileged IPC has its own sender/URL checks. The handler separately blocks renderer-initiated navigation to an untrusted top-level origin, including from a compromised selected server or bundle dependency. The allowlist is:
1. Same-origin as the window's current URL (normal in-app navigation).
2. The bundled instance-picker `file://` URL exactly (not `file://` generally — an attacker-controlled `file://` navigation to an arbitrary local path is still blocked).

Credential-bearing HTTP(S) URLs are refused even on the current origin. The
renderer cannot expand this policy: its connected-origin IPC/state/preload method
has been removed. The same current-URL policy controls internal invitation
interception in `setWindowOpenHandler`.

Anything else is denied (`event.preventDefault()`) and logged as a warning in the main process's console.

`setWindowOpenHandler` is separate: it governs `window.open()`/new-window requests (used for `/join/*` deep-link interception and external-link handling), not same-window top-level navigation.

## Screen-source enumeration

`get-screen-sources` (added with the screen-share setup screen) hands the renderer a 320x180 thumbnail of every screen and every open window. The renderer runs the instance's web client, which is remote code, so this is the same trust boundary `will-navigate` is about: before the setup screen existed, that pixel data reached the renderer only as the result of a `getDisplayMedia()` call, which Chromium gates behind transient activation. An `ipcMain.handle` has no such gate — a page could otherwise poll it on a timer and quietly collect snapshots of whatever the user has open.

The gate is `screenEnumerationDecision()` in `screenSharePolicy.ts` (pure, unit-tested next to `screenSharePickerMode()`), applied in `main.ts`: the sender must be the main window's `webContents`, the window must be focused, and a call inside the 1 s cache window is answered with the previous serialized list rather than a fresh capture. `get-screen-share-picker-mode` carries the sender guard too. Both the NativeImage list and the serialized one are dropped once the display-media request is answered, so no thumbnail is pinned for the life of the process.

What this does **not** do is make a hostile instance safe: a web client the user has the app focused on can still ask, and a share the user actually starts sends real frames. It bounds silent background collection, which is the part the user has no signal for. The honest mitigation for the rest is the same as everywhere else in this document — only connect the desktop app to instances you trust.

## Developer ID signing & notarization — NOT done, exact steps to procure

No desktop release build carries a Developer ID or CA-issued signature, and there is no notarization step. Beyond that the posture differs per platform:

- **macOS — ad-hoc signed, not unsigned.** `scripts/macSign.js` runs last in the `afterPack` hook and re-seals the packaged bundle with `codesign --force --sign - --timestamp=none`: first every `.node`/`.dylib` under `Contents/Resources` (which `--deep` does not reach), then `--deep` over the whole `.app`, then a `codesign --verify --deep --strict` so a bad seal fails the build. This exists because packaging *invalidates* the ad-hoc signatures the prebuilt Electron binaries ship with — it renames the executable, rewrites `Info.plist`, injects `app.asar`, and (in the same hook) deletes files under `Contents/Resources`. macOS reports an invalid signature as "Veyvox.app is damaged and can't be opened", with no "Open Anyway" affordance anywhere in the UI, so re-sealing is what makes the app openable at all. What the ad-hoc signature gives is a valid bundle seal and nothing more. It does **not** give notarization (first launch still shows the Gatekeeper prompt, cleared via System Settings → Privacy & Security → Open Anyway), it does **not** give a team identifier (so macOS auto-update stays unavailable — see below), and it does **not** give a stable cdhash across releases (so macOS drops Input Monitoring and Screen Recording grants on every update, meaning global keybinds and screen sharing must be re-authorised each time).
- **Windows — unsigned.** No certificate is configured, so installers carry no Authenticode signature and users meet the SmartScreen "Windows protected your PC" prompt.
- **Linux — unsigned.** AppImage and `.deb` artifacts carry no signature, and releases are not served from a GPG-signed apt repository.

`CSC_IDENTITY_AUTO_DISCOVERY: "false"` is set for every platform in the matrix and only stops electron-builder from hunting for an identity in the runner's keychain; it is not what makes the macOS bundle ad-hoc signed. `macSign.js` decides that for itself, from `CSC_LINK`/`CSC_NAME` (see step 5 below).

Procuring real certificates is a real-money, real-identity action outside what can be done in code, so it remains a deliberate, previously-accepted gap — documented here so a maintainer can execute it later without re-deriving the steps.

### macOS: Apple Developer ID + notarization

1. **Procure an Apple Developer Program membership** (~$99/year) at https://developer.apple.com/programs/. Requires a real Apple ID and (for an org) a D-U-N-S number.
2. **Generate a "Developer ID Application" certificate** via Xcode (Settings → Accounts → Manage Certificates → +) or the Apple Developer portal (Certificates → + → Developer ID Application). Export it as a `.p12` file with a password.
3. **Base64-encode the `.p12`** and store it as a GitHub Actions secret (e.g. `MACOS_CERTIFICATE`), plus the export password as `MACOS_CERTIFICATE_PWD`.
4. **Create an App Store Connect API key** (or use an app-specific password) for notarization: App Store Connect → Users and Access → Integrations → App Store Connect API → generate a key with the "Developer" role. Store the key ID, issuer ID, and the `.p8` key content as secrets (e.g. `APPLE_API_KEY`, `APPLE_API_KEY_ID`, `APPLE_API_ISSUER`).
5. **In `release.yml`'s macOS job**, replace `CSC_IDENTITY_AUTO_DISCOVERY: "false"` with the real signing identity env vars electron-builder expects (`CSC_LINK` pointing at the decoded `.p12`, `CSC_KEY_PASSWORD`), and add electron-builder's notarization config (`mac.notarize` in `electron-builder.yml`, or the `afterSign` hook pattern electron-builder documents) referencing the App Store Connect API key secrets from step 4. Setting `CSC_LINK` also switches the ad-hoc fallback off: `macSign.js`'s `hasRealSigningIdentity()` returns true as soon as either `CSC_LINK` or `CSC_NAME` is present and returns without touching the bundle, leaving the signing to electron-builder. Note the exact variables — the check is `CSC_LINK || CSC_NAME`; `CSC_KEY_PASSWORD` is not part of it, so a build that exported only the password would still get ad-hoc signed over the top.
6. **Verify** with `codesign --verify --deep --strict` and `spctl -a -vv` against a built `.app`, and `xcrun notarytool history` to confirm the notarization ticket was issued, before shipping to users.

### Windows: code-signing certificate

1. **Procure a code-signing certificate** from a CA in Microsoft's trusted list (e.g. DigiCert, Sectigo) — either an OV certificate (~$300-500/year, subject to a SmartScreen reputation ramp-up) or an EV certificate (~$300-600/year, immediate SmartScreen trust, requires a hardware token or cloud HSM such as Azure Key Vault / SignPath).
2. **Store the certificate** as a GitHub Actions secret. For an EV cert on a hardware token, a cloud HSM signing service (e.g. Azure Trusted Signing, SignPath.io) is the practical path for CI — a physical USB token can't be plugged into a GitHub-hosted runner.
3. **In `release.yml`'s Windows job**, set `CSC_LINK`/`CSC_KEY_PASSWORD` (traditional cert) or wire electron-builder's `win.signtoolOptions`/custom sign hook (HSM-backed signing) per whichever provider is chosen.
4. **Verify** with `signtool verify /pa` against a built `.exe`/NSIS installer before shipping.

### Linux

AppImage/`.deb` distribution does not require a paid certificate; Linux package managers rely on repository-level trust (e.g. a GPG-signed apt repo) rather than binary code signing. If Veyvox ever ships via a `.deb` apt repository, GPG-sign the repository metadata — this is a separate, lower-priority item from macOS/Windows signing and is not detailed further here.

### Known gap: auto-update without a verifiable signature

`main.ts`'s `initAutoUpdater()` runs on every build except those whose updates are `external` (Flatpak), where it returns before loading the updater (`electron-updater`'s GitHub provider, configured in `electron-builder.yml`'s `publish:` block; first check 10s after launch, then every 4 hours). What that buys differs per platform:

- **Windows — updates install without a code-signature check**, because there is no signature to check: the app is unsigned, so `electron-updater`'s NSIS path has no publisher name to validate the downloaded installer against. A compromised GitHub release or publishing token could therefore ship a malicious update that installs with nothing to alert the user. (Releases are served over HTTPS, so a plain network MITM is not the concern here.)
- **macOS — auto-update is unavailable, not merely unverified.** There *is* a signature, but it is ad-hoc. Installing in place goes through Electron's native `autoUpdater` (Squirrel.Mac), which will only swap in a bundle whose code signature matches the running app's. An ad-hoc signature carries no team identifier and its cdhash changes with every build, so no new release can ever match. The app therefore runs in `manual` mode: `electron-updater` only checks, and the update prompt links to the download page. Until Developer ID signing lands, macOS users have to download new releases by hand. Measured on a shipped 1.0.3 build, and see "The exact mechanism" below.
- **Linux — no signature check either.** `electron-updater` selects its AppImage or `.deb` updater from how the app was installed; neither verifies a signature, and the artifacts are unsigned.

Once Developer ID / Authenticode signing (above) is wired up, `electron-updater` will verify the update package's signature before install on Windows, and Squirrel.Mac will be able to validate macOS updates at all. Until then this remains a known gap.

#### The exact mechanism

Squirrel.Mac validates a staged update against the **running app's designated requirement**. For an ad-hoc signed bundle, `codesign` derives that requirement from the binary's own code directory hash. Read off a shipped 1.0.3 build:

```
$ codesign -d -r- /Applications/Backspace.app
Executable=/Applications/Backspace.app/Contents/MacOS/Backspace
# designated => cdhash H"4a9e49fe20f82802702a4e9d752748e990909659"

$ codesign -dv /Applications/Backspace.app
CodeDirectory v=20400 size=302 flags=0x2(adhoc) ...
Signature=adhoc
TeamIdentifier=not set
```

A 1.0.4 binary has a different cdhash, so it cannot satisfy `cdhash H"4a9e49fe…"`. This is not a flaky or intermittent failure: it is arithmetically impossible for every past and future release while the build is ad-hoc signed. A Developer ID signed bundle instead reports a requirement anchored to the certificate, which every later build from the same team satisfies:

```
designated => identifier "com.example.app" and anchor apple generic and
  certificate leaf[subject.OU] = "TEAMID"
```

`~/Library/Caches/io.github.bernardokcosta.backspacefork.ShipIt` exists but is empty on affected machines: Squirrel created its state directory, failed validation, and wrote nothing.

**The app now measures this at runtime** rather than hardcoding "macOS cannot update". `packages/desktop/src/updateCapability.ts` runs the `codesign -d -r-` probe, classifies the requirement, and reports `manual` for a bare cdhash and `auto` for anything certificate-anchored. Consequences: `autoDownload` is off in manual mode (the ad-hoc build was otherwise pulling the full release archive on every check and storing it twice, 228 MB measured, for a file it could never apply), no Restart button is offered, and the copy says plainly that the build cannot update itself. **When a Developer ID lands in CI, that probe flips to `auto` on its own with no code change.** See [desktop.md](desktop.md) for the full update flow.

## Experimental native SDR capture

The borderless native binding is privileged-only: it accepts bounded request
ids/callbacks from main, never an arbitrary renderer. Allowed consent creates
an expiring one-use preparation required by native start; cancellation and
environment shutdown retire it. The permission TSFN is unreferenced so an
unanswered OS dialog cannot keep the process alive, and cleanup stops the
polled/cancellable OS operation before releasing callback ownership. No OS
privacy setting, registry value, Electron sandbox or fuse is disabled. Another
application can still require Windows' indicator for its own capture.

Consent is reached only through validated Force SDR source preselection, not
an independent renderer permission IPC. Before Chromium/raw capture main waits
for consent, checks the original frame/focus/generation again, and timestamps
its prepared source. The display-media handler must confirm the same source
once before native start can consume both the host grant and native permission
preparation. Expired preselection denies capture instead of opening a fallback
picker. Native/session failures never publish raw video as a successful SDR
share. Ordinary capture remains a separate user choice, not a failure fallback.

The opt-in SDR work under `native/sdr-capture` now has a narrow main/preload
bridge and web track integration. Windows packaging verifies its target-only
native resource before fuse checks; this is not a runtime capture test. Only
privileged code loads the addon and resolves a native source from the trusted
desktop enumeration/display origin. The renderer cannot pass an HWND,
HMONITOR, module path or raw texture handle to the native-start IPC.

Main accepts native acquisition only after an accepted Force SDR preselection
for its focused main frame; its grant expires after 30 seconds, is consumed
once and is revoked on navigation. IPC checks both sender and senderFrame,
normalizes geometry/rate and binds configure/stop to the owning session. A
legitimate active share survives alt-tab. Navigation, renderer loss, close and
quit stop native capture. Existing clients never requesting Force SDR do not
start this path.

The existing `selectScreenSource(null)` cancel event also invalidates pending
preselection/generation/grants, including an async source lookup that resolves
after setup closes. Foreign/subframe display-media requests are denied before
they can consume the app's selected source. Client AbortSignals dispose a
pending native start even when its session reply arrives late; publication
relinquishes setup abort ownership rather than stopping its transferred track.

Force SDR preselection refreshes source identity without thumbnails/icons, so a
later tile click does not depend on retaining another window's old pixels.
Focus/main-frame/generation are checked before and after resolution; stale
async completions cannot arm a later request. Source ids are matched exactly
against that trusted result. The HWND is the first window-id field; the final
bounded numeric bookkeeping suffix is preserved, not assumed to be zero.

The isolated `--mode capture` fixture supplies the handle of a test window it
created, then uses the production controller/IPC/preload. No sandbox,
context-isolation or fuse setting is weakened. Only transferable VideoFrames
reach the page. Preload keeps at most one early frame in its isolated world
until the start reply proves the session id, and closes stale-session frames;
a new document cannot receive a prior session's in-flight texture.

The worker reserves at most three output textures across active/retired
sessions; callback/GPU references retain those permits until the physical
texture is released. A bounded TSFN queue drops superseded frames. Stop,
environment cleanup and terminal errors stop/join the worker; source closure
is checked even when a provider omits WGC's Closed event. Controlled-source
navigation/destruction tests pass on x64. The full getDisplayMedia selection
flow, received HDR comparison and real ARM64 capture acceptance remain pending;
the fixture is not proof of the whole application flow.

## Not verified

What follows is what has and has not actually been checked, so the sections above are not read as broader assurance than they are.

- **Fuse states are verified on every packaged target, by the release workflow.** The "Verify Electron security fuses" step of `release.yml` reads the three fuses out of all six packaged binaries (macOS, Windows and Linux, x64 and arm64) and fails the build on a missing binary or a wrong state. It matters because `flipElectronFuses()` resolves the binary path differently per platform. A local `electron-builder` run has no such check: use the `electron-fuses read` command above.
- **The current-URL-only navigation deny handler still needs packaged acceptance.**
  Its policy and preload retirement are unit-tested; packaged foreign-navigation
  wiring remains a hosted installed-acceptance gate, not a claimed local result.
