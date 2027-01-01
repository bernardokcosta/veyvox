# Android app

A native app for Android 9 and later, on 64-bit ARM and Intel (`arm64-v8a`, `x86_64`). It is the
same user interface as on a computer (`crates/ui`), in the layout for phones
([mobile-ui.md](mobile-ui.md)), and the same calls, connection and storage
([clients.md](clients.md)). There is no web view in it but for games and players of other sites.

The two ends of the range, Android 9 and the newest one, are what to test a change on.

## Parts

| Where | What |
|---|---|
| `crates/android/java` | the activity, services and receivers, and whatever only Java can ask of Android |
| `crates/java` | the way between Java and Rust: one method on each side, and JSON that Rust has types for |
| `crates/android` | the window, the keyboard, notifications, files, secrets, web views; the library that Java loads |
| `crates/native` | what the apps that draw themselves have in common |
| `crates/audio`, `crates/video` | devices, cameras, the screen and codecs of the phone (`system/android`) |

Rules:

- **Rust has no reason to wait for the main thread**, unless a person has to answer. Java calls
  Rust only to say something, but for `hidden`: Android takes the surface away after it.
- **The page belongs to the app, not to the activity.** One thread draws, from the first activity to
  the end of the app. A call goes on when Android takes the window and makes another one.
- **`unsafe` only at the edges**: `crates/java`, `window/view.rs`, `log.rs` and `entry.rs`.
- Java has no libraries beyond the SDK, and is compiled with warnings as errors.

## Window, fingers and keyboard

- Java has a `SurfaceView` between the bars of the system, and Rust draws on it with Skia and
  OpenGL. A turn of the phone, folding, the keyboard, the theme and the language keep the activity.
- One pixel of the page is as many of the screen as Android says, times the size of text that the
  person chose, between 0.85 and 1.3. Edges are rounded to pixels of the screen.
- The keyboard of the screen writes in a copy of the field (`Typing.java`): it cannot wait for the
  page. `text.rs` says whose version counts. What it covers is taken from the page.
- Keys of a real keyboard work as on a computer, with Ctrl too.
- Back closes one thing: a layer, then a screen. At the start it leaves the app, which goes on in
  the background.
- While nobody sees the app nothing is drawn, and clocks of the page stand still.

**Reading aloud.** Android gets the tree of the page (`spoken.rs`), only after somebody asked: names,
roles, states, what can be pressed or written in, and what is announced by itself. Exploring by
touch, moving by swipes and double taps work as in other apps. TalkBack reads nothing but the name
of a message, so its text is part of that.

## Calls

- Calls are threads of the app; a phone allows no programs of its own. Sound goes through `AAudio`
  as communication, so the volume keys and the echo canceller are those of a call. Headsets with
  a cable, over USB or Bluetooth, the earpiece and the speaker can be chosen, and the page follows
  what is plugged in.
- **Codecs.** H.264 and H.265 are what the phone has in hardware, H.265 only if a chip does it; VP8, VP9 and AV1 as in
  [voice.md](voice.md). A camera sends VP8.
- **Heat and battery.** While the phone is warm or saves its battery a call sends at most 20
  pictures a second, and when it is hot 12 at half the size (`quality/effort.rs`). What was
  chosen counts again as soon as the phone is well. Sound is never touched.
- **At the ear** the screen turns off, but only while the earpiece is used.
- `CallService` is a foreground service for as long as there is a call. It shows who is in it, with
  buttons to mute and to leave. Its type is `microphone|mediaPlayback` once the microphone is
  allowed, else only `mediaPlayback`. It starts only while the app is seen, as Android wants it.
- The camera is off while nobody sees the app, because Android takes it away.
- **Sharing the screen**: Android asks every time, and from version 14 offers one app too. The chip of the system ends it as well as the button.

## Notifications

The app decides what is worth one as on a computer ([sounds.md](sounds.md)); the switch is in the
settings under Android. Private messages with friends, mentions, messages in channels and calls each have a
category of Android.

- A conversation has one, with its newest message. It goes when that is read, here or elsewhere.
- **Buttons**: answer and mark as read; accept and decline. While nobody sees the app its
  connection may be cut, so a button signs in by itself, does it and leaves (`closed.rs`).
- A ring fills a locked screen with the caller's name and nothing else of the app, and ends when
  somebody else answers or after a minute.
- On a locked screen that hides private things only "New message" is seen.
- Texts are in the language that was chosen in the app (`Labels.java`).

**While the app is closed.** Android freezes an app that nobody looks at after about a minute, and
ends it later. Only an app that delivers for others can wake it: Veyvox uses the one that the
person chose, by the rules of [UnifiedPush](https://unifiedpush.org/). It hands over bytes that
only this app can read; see [push.md](push.md). Without one, notifications come for as long as
Android lets the app run, and the settings say so. Google's own service is not used: it needs a
key of one project, which every server and every build of its own would have to share.

## Files, secrets and other apps

- A chosen file is copied before it is used: another app can take it away at any time. What is
  saved goes to the downloads of the phone.
- Another app can share text, pictures and files with Veyvox. The person then chooses the
  conversation, and nothing is sent before they press send.
- Sessions are encrypted with a key that never leaves the phone (`Secrets.java`), and backups of
  Android leave the app out.
- `http://` addresses work, after a warning: everybody on the way can read along.
- Links open the app that the person chose for them.

## Games and players

Each is a web view that lies behind what Rust draws, which is transparent there. So menus and
dialogs are in front of it, and only Rust knows for whom a finger is (`Touches.java`). A web view
gets the page of the game and nothing of the app; what it may ask is what
[games-platform.md](games-platform.md) says. A game can hide the bars, choose how the phone is held
and keep the screen on, until it is left.

## Permissions

Nothing is asked for at the start, and everything when it is first needed: microphone, camera,
notifications after signing in, Bluetooth in the settings. After a refusal the settings under
Android say what is off and open those of the system.

## Coming from the app before 1.19

It has the same name and key, so Android puts this one in its place. The server, the session and
drafts of the app that was a web view are taken over once (`adoption.rs`, `crates/old-app`), and
its files deleted after that worked.

## Build and test

It needs the target of Rust (`rustup target add aarch64-linux-android x86_64-linux-android`), a JDK
of 17 or later, and of the Android SDK `platforms;android-36`, `build-tools;36.0.0` and
`ndk;30.0.16248370`. An older NDK does not fit WebRTC, which is downloaded and checked.

```bash
cargo build -p veyvox-package
target/debug/veyvox-package library --arch arm64 --ndk "$ANDROID_HOME/ndk/30.0.16248370"
target/debug/veyvox-package library --arch x64 --ndk "$ANDROID_HOME/ndk/30.0.16248370"
target/debug/veyvox-package apk --arm64 <library> --x64 <library> --out dist
bash crates/android/tests/smoke.sh      # with the app in an emulator, and target/debug/veyvox
```

- `library` prints where it is. It uses the profile `phone`: small, but for what draws and
  works on sound and pictures. `--profile dev` is there sooner.
- `apk` writes `Veyvox-<version>-android.apk` and its checksum. A tag is signed with the key of
  releases (`ANDROID_RELEASE_KEYSTORE_BASE64`, `ANDROID_RELEASE_KEYSTORE_PASSWORD`) and fails
  without it. Everything else gets a key for tries, and cannot replace a released app.
- The number of a version for Android has a beta before what it becomes; there is room for betas
  of `x.y.0` only.
- `smoke.sh` signs in, reads, writes, turns the phone, sends a file and starts again, by the names
  that a screen reader gets. CI runs it for every change of the app (`mobile-android.yml`).
- What the app says about itself is in the log of the phone: `adb logcat -s Veyvox`.

An emulator has no earpiece, no proximity sensor and no codecs in hardware: try those on a phone.
