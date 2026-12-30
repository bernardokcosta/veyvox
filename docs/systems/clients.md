# Clients in Rust

How the app for Windows, macOS and Linux is built, and what it has in common with the one for
[Android](mobile-native.md). It takes the place of the Electron app in [desktop.md](desktop.md).

## The operating system

`crates/platform` is what belongs to each system: it knows no screens, no server and no
settings. `crates/desktop` connects it with the user interface in `crates/ui`, which asks for
everything through the trait `Host`.

| Module of `platform` | Windows | macOS | Linux |
|---|---|---|---|
| `tray` | notification area | menu bar | StatusNotifierItem and dbusmenu over D-Bus, no GTK |
| `notices` | toasts | UserNotifications, only in a bundle | `org.freedesktop.Notifications` |
| `keys` | raw input, on its own thread | event tap, needs Accessibility | XInput2 on X11, the portal GlobalShortcuts on Wayland |
| `autostart` | `Run` in the registry, and what the Task Manager turned off | `SMAppService`, macOS 13 and later | `~/.config/autostart`, not in Flatpak |
| `instance` | named pipe | socket in `TMPDIR` | socket in `XDG_RUNTIME_DIR` |
| `badge` | picture over the icon in the taskbar | Dock | Unity launcher API |
| `power` | power notifications | NSWorkspace | logind |
| `registration` | `HKCU\Software\Classes`, AppUserModelID | the bundle | `xdg-settings`; the desktop file comes with the package |

Rules:

- **Nothing of the system on the thread of a caller that cannot wait.** What a system tells
  comes from a thread of its own, through a closure that must not wait.
- **`unsafe` only here**, in small modules, each block with its reason.
- **One name.** `platform::identity` has the name, the id and the link schemes. With
  `VEYVOX_DESKTOP_DATA` the app is another one for the system (`Identity::beside`): it runs
  beside the real one, and registers no links.
- A script (`--features stage`) gets nothing of this: `System::begin` is never called, and
  `Host` then answers that the computer cannot do it.

### The window

`desktop::shell` stands between winit and the page.

- Closing hides the window. Only `Quit` in a menu, or Cmd+Q, ends the app.
- While it is hidden nothing is drawn (`Occluded`). Wayland has no hidden windows: there its
  picture is taken away, and comes back with the next one (`platform::wayland`).
- Size, place and whether it is maximized are in `window.json`. A place on a screen that is gone
  is forgotten. Wayland does not tell the place.
- `--hidden` starts with only the icon in the tray. macOS cannot pass it at login, so there the
  kept choice counts when the system says that a login started the app.
- Other threads give an `Order` to the thread of the window. They never touch it.

### What comes from outside

A click on a notification, a link and the tray end as `ui::Call`. `Call::Open` has a `Goal`: a
conversation, the friends, an invite, or the new version of the app. It waits until somebody is
signed in, except for the last.

Links are `veyvox://join/<code>`, `veyvox://join/<code>@<server>` and
`veyvox://channel/<space or @me>/<channel>`, and the same with `backspace://`. An invite of
another server is refused with a message: its code could belong to something else here.

After sleep, and when somebody comes back to the window, `Call::Check` asks the connection
whether it still works.

### Who is told about what

`client::world::alerts` has the rules for messages: mutes, the level of the space and of the
channel, mentions. `ui::alerts` adds what only this device knows, and is a pure function from
an update to a notification and a sound.

- No notification while somebody uses the window; no sound either for the conversation in it.
- `dnd` silences everything. The first second after the start is quiet.
- `Alert::raise` is the only place that acts. The sound engine belongs there.
- The number on the icon is `World::waiting`: unread direct messages, mentions, and people who
  want to be friends.

### Keys in every window

Keys are places on the keyboard (`KeyboardEvent.code`), and a button of the mouse can be among
them. The app only listens and never takes a key away from other programs. Without chosen keys
nothing listens. A press that is older than a second when a call asks is thrown away.

On Wayland the desktop has the keys. It is asked when somebody opens the settings of the keys,
and from then on at every start (`desktop-keys.json`).

### Taking over the Electron app

At the first start, when there is no `settings.json`, `desktop::adoption` reads the folder of the
Electron app: server, session, language, colours, size, columns, keys, drafts, notifications and
how it starts. The session goes to the keychain. `crates/old-app` reads the LevelDB of
Chromium itself, on a copy of the files, and never writes there. Nothing of it is logged. If it
cannot be read, the app starts as a new one.

What was chosen for calls is kept as it was in `adopted-voice.json`. Nothing reads it yet.

### New versions of the app

`crates/desktop/src/update/` finds, loads and installs them. `way.rs` and `machine.rs` are pure
rules, `source.rs` is the only part with a network.

| How the app got here | What it does (`Host::update_way`) |
| --- | --- |
| Setup for Windows (`Uninstall Veyvox.exe` is beside the program) | `Own`: loads and installs |
| AppImage in a folder that can be written to | `Own` |
| `.deb`, `.rpm`, macOS, a copy, a build without a key | `ByHand`: says so and links to the page |
| Flatpak (`FLATPAK_ID`) | `Elsewhere`: nothing |

- **When.** 10 seconds after the start and every 4 hours; after failures in 5, 15, 45 and 135
  minutes. A debug build only looks if somebody asks or an address is given.
- **What.** `veyvox-update.json` and its signature from `releases/latest/download/`. `latest` is
  never a beta, so whoever has a beta gets the next version for everybody. Only a version that is
  higher than the own one counts. If the list has no package for this computer, the app says that
  there is a version and links to the page.
- **Loading.** Only over HTTPS, also after a redirect. The package goes to `update/` in the folder
  of the app, where never more than one version is. What broke off goes on where it was. Size and
  SHA-256 have to be those of the list.
- **Installing.** When somebody asks for it, or when they quit and a version is ready. Never by
  itself, so no call is interrupted. The package is read and compared once more right before.
  - Windows: the setup runs with `--updated /S`, and `--force-run` if the app should start after
    it. The setup waits until the app has ended. The package is open while it runs, so that nobody
    can write to it or replace it: the setup gets the open file as its input.
  - AppImage: the new file is written beside the old one and takes its place in one step. A name
    with a version in it becomes the new name; any other name stays.
- **Telling.** `crates/ui/src/upgrade.rs` shows a card until somebody chose, and a notification if
  they use another window. "Later" is about one version (`update-state.json`).

**What the signature protects from.** A release is signed with a key that is not on GitHub. The app
has the public half, `VEYVOX_UPDATE_KEY` when it is built. So whoever takes over the releases, the
account or the connection cannot give the app another program. They can hold back a new version, or
show the last one again, which is not installed because it is not newer. It does not protect from
whoever has the private key, or from a program that already runs with the rights of the same
person: that one can change the app itself. Without a key the app trusts nobody: it reads a version
number, installs nothing, and links to a fixed address.

`VEYVOX_UPDATE_ADDRESS` and `VEYVOX_UPDATE_KEY` as variables of a running app only count in debug
builds.

### When the app fails

`crates/desktop/src/recovery/`. The window that helps has the buttons of the old app: try again,
install or look for a version, another server, the page with the releases, a diagnosis to copy,
quit. It is a process of its own (`--recovery=<code>`), draws without the graphics card where the
system lets it, and uses nothing of the app but its folder.

| What happened | What follows |
| --- | --- |
| The window fails (a panic, or an error of the system) | A new start, hidden if it was hidden. Within 5 minutes after the last one: help (`render-gone`) |
| Two starts in a row were not there for 5 seconds | Help (`renderer-stalled`) |
| The window does not answer for about 40 seconds (Windows, release builds) | Help (`unresponsive`) |
| The window that helps fails too | A dialog of the system with the address of the releases |
| The server does not answer for 10 seconds after the start | The same card inside the app (`load-failed`). It goes away once the server answers |

- `start.json` has how the last starts went. Whoever tries again and fails is back at once, and the
  second try is without the graphics card too.
- `crash.json` has the last failure: version, system, time, thread, and the line of the source
  code. A message is only in it if it is a constant of the source code: one that was put together
  may have the text of a message, an address or a token in it. Nobody sends it anywhere.
- A file of the app that cannot be read any more is kept as `<name>.json.damaged`, and the app goes
  on without it.
- A script shows these pages with `VEYVOX_STAGE_PAGE=recovery` and `VEYVOX_STAGE_UPDATE`
  (`crates/desktop/src/stage.rs`).

## The engine for pages

Games, and the players of other sites in the chat, are pages of others. `veyvox-embed` shows them
(`crates/embed`; what a game sees of it is in
[games-platform.md](games-platform.md#in-the-app-for-computers)). It is one process for all pages. The
app starts it with the first one, ends it two minutes after the last, and goes on without it when it
breaks. It gets orders and gives news over its input and output, like the programs for calls and films
(`veyvox_pages::engine`), and pictures through a texture of the graphics card on Windows, and through
shared memory elsewhere.

**Two parts.** Chromium has about 150 MB, and many people never open a game. So the packages only have
the small part, which is ours, and Chromium is a file of its own in every release:

| | In the package of the app | `Veyvox-<version>-<system>-<arch>.engine.tar.xz` |
|---|---|---|
| What | `veyvox-embed`, on Windows `veyvox-embed.dll` | Chromium as the project CEF builds it, with its licences |
| Who can change it | whoever can change the app | nobody: it is in the [signed list](#the-signed-list) |

`desktop::pages::shelf` loads it when somebody opens the first page, and shows how far it is. It takes
only the list of its own version, and compares size and SHA-256 before anything is unpacked. It is then in
`engine/<version of CEF>` below the folder for what can be loaded again (`%LOCALAPPDATA%\Veyvox\cache` on
Windows). A new version of the app with the same CEF loads nothing, and another one removes the old folder.
If it cannot be had, a card says why and offers the browser.

- **Windows:** Chromium only has its sandbox if a program of CEF starts it. That is `bootstrap.exe`, which is
  copied to `veyvox-embed.exe` and loads our part from beside it. The uninstaller removes the folder.
- **Linux:** the sandbox needs user namespaces. Where they are forbidden, the engine does not start and the card
  offers the browser. It never runs without the sandbox, so not as root either.
- **macOS:** one program is enough for all processes. The app is signed without the hardened runtime, so it can load
  Chromium from another folder.

**A new CEF:** change `cef` in `Cargo.toml`, `ENGINE` in `crates/update`, and the addresses and digests in
`crates/package/src/downloads.rs`. A test compares them. Take one often: it is how pages of others get the
corrections of Chromium.

**On your own computer:**

```bash
export CEF_PATH=$(cargo run -p veyvox-package -- cef)   # loads it once
cargo build -p veyvox-embed --lib                       # --bins on Linux and macOS
cargo run -p veyvox-package -- chromium --out packages  # the file of a release
```

It needs CMake, Ninja and a C++ compiler on Windows and macOS. If the path of the target folder is long,
Windows refuses it: use a short `CARGO_TARGET_DIR`. `VEYVOX_EMBED_PROGRAM` names the program for the app and
for `cargo test -p veyvox-embed --test engine -- --ignored`, which plays a game that tries what it may not do.
On Windows that is a folder with the files of the pack, `bootstrap.exe` as `veyvox-embed.exe` and
`veyvox_embed_engine.dll` as `veyvox-embed.dll`; `scripts/try-embed.sh` puts it together. On Linux and macOS
`VEYVOX_EMBED_ENGINE` says where Chromium is, and on Linux `LD_LIBRARY_PATH` too. `VEYVOX_EMBED_MUTE=1` plays
nothing aloud.

## Packages

`crates/package` (the program `veyvox-package`) makes what people install from three programs:
the app (`veyvox-desktop`), the engine of its calls (`veyvox-call`) and the small part of the
[engine for pages](#the-engine-for-pages) (`veyvox-embed`), which lie beside it.

| Package | Names end in | How it is replaced by a newer one |
|---|---|---|
| Windows, NSIS | `-win-x64.exe`, `-win-arm64.exe` | itself, silently |
| Debian | `-linux-amd64.deb`, `-linux-arm64.deb` | by the person |
| RPM | `-linux-x86_64.rpm`, `-linux-aarch64.rpm` | by the person |
| AppImage | `-linux-x86_64.AppImage`, `-linux-arm64.AppImage` | itself |
| macOS | `-mac-x64.dmg`, `-mac-arm64.dmg` | by the person |

They start with `Veyvox-<version>`. `scripts/package-app.sh <folder>` builds the programs and
all packages of the computer it runs on. It needs, besides Rust:

- **Windows:** Visual Studio with C++ and CMake, its runtime for redistribution, and Git Bash;
- **Linux:** what the job `build` of `release.yml` installs. The packages need the glibc of
  where they were built or a newer one, so a release is built on Ubuntu 22.04 (glibc 2.35);
- **macOS:** the command line tools of Xcode, CMake and Ninja. The app needs macOS 12.3.

What it takes from others, it downloads in one fixed version and checks its SHA-256
(`downloads.rs`): NSIS, the runtime of the AppImage, WebRTC, CEF, and on Linux a clang.

### Taking the place of the Electron app

The packages have the identity of the Electron app, so that they replace it and do not stand
beside it. None of this may change:

- **Windows:** the GUID of the uninstall entry, `Veyvox.exe`, the folder, the AppUserModelID.
  The installer removes the files of Electron by name, renames a folder and shortcuts called
  "Backspace Fork", and closes the running app. Per person or for everybody stays as it was.
- **Debian:** the package `veyvox`, `/opt/Veyvox/veyvox` and `/usr/bin/veyvox`. It replaces
  `backspace-fork`, and leaves a link where the old updater starts the program again.
- **AppImage:** the old updater writes the new file over the old one.
- **macOS:** the bundle id and `Veyvox.app`.

`latest.yml`, `latest-mac.yml`, `latest-linux.yml` and `latest-linux-arm64.yml` are only for
installed Electron apps, which find the new app through them. There are no `.blockmap` files:
without them that updater downloads the whole file.

An uninstaller removes what its installer brought and nothing else. What belongs to people
stays: the folder of the app, and the profile of the Electron app.

### The signed list

`veyvox-update.json` names every package with its size and SHA-256, and
`veyvox-update.json.sig` is its Ed25519 signature (`crates/update`). The app trusts only the
public key that it was built with. Without one it does not update itself.

Whoever publishes makes the pair once, on their own computer:

```bash
cargo run -p veyvox-package -- key --out <new file>   # prints the public key
```

The public key goes into the variable `VEYVOX_UPDATE_KEY` of the repository on GitHub, and what
is in the file into the secret `VEYVOX_UPDATE_SECRET`. Keep the file somewhere safe and offline:
without it, no installed app can ever be updated again.

### Trying the packages

- `cargo test -p veyvox-package`: every text that the packages are made from.
- `cargo test -p veyvox-package sandbox -- --ignored --test-threads=1`, on Windows: runs real
  installers which see only a registry and folders of their own, and stop if they see more.
- `veyvox-desktop --once` opens the window, draws one picture and ends. It fails if there is
  no picture or if the app runs already.
- `scripts/verify-installed-update.mjs` installs an Electron release, replaces it, starts the
  new app and removes it. It refuses to run outside of the machines of GitHub.
