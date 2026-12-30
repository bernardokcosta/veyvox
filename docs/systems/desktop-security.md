# Security of the app for computers

What the app for Windows, macOS and Linux trusts, and what stands between it and everything else. How
it is built is in [clients.md](clients.md); how a page in a browser is protected is in
[web-security.md](web-security.md).

## What is trusted

| | |
|---|---|
| The app itself | its interface, texts, fonts and icons are in the program |
| The server that the person chose | with their messages, calls and files. **Not with code**: nothing that a server sends is run or drawn as a page by the app |
| The keychain of the system | with the sessions |
| Programs with the rights of the same person | not kept out: they could change the app itself |

Everything else is untrusted: what people write, pictures and films, links, games, the players of other
sites, and other programs on the computer that talk to it.

The interface is drawn by Rust, without a web page and without scripts. So text of a message cannot
become code, and there is no bridge between a page and the system that has to be guarded.

## Three programs

| Program | What it does | What it may |
|---|---|---|
| `veyvox-desktop` | the window, the connection to the server | has the session, and does what the system allows |
| `veyvox-call` | microphone, camera, screen, sending and receiving in calls; films and songs in a second process | gets no session. Reads what others send, so a mistake in a decoder does not reach the program with the session |
| `veyvox-embed` | games, and the players of YouTube, Vimeo and Spotify | pages of others, in the sandbox of Chromium |

The app starts both others and starts them again when they end. They talk over their input and output, so
no other program can join in. `veyvox-call` has no sandbox of its own: it runs with the rights of the
person, and it knows the environment of the app.

## Pages of others

Nothing but `veyvox-embed` shows web pages. It never runs without the sandbox of Chromium: where
that is not possible, as on a Linux without user namespaces, the app offers the browser instead.

- **A page of our own is around every guest.** The engine answers it itself, without a network. Its
  policy allows nothing except the one frame.
- **A game** has the sandbox of a frame (`allow-scripts allow-pointer-lock`), never with the origin of
  the server. It loads only what belongs to its own version. What it can ask the app for is in
  [games-platform.md](games-platform.md).
- **A player** is one of three addresses, the same three that the server allows in a browser
  (`crates/pages/src/fence.rs`).
- Nobody gets a permission, a download, a dialog for files or a sign-in of HTTP, and nobody starts another
  program. Only a player opens a window, only after a click, and that is the browser of the system.
- What pages store is in memory and gone with the engine.
- Variables and arguments of the app cannot switch Chromium's protection off: it ignores the command line.

Chromium itself is not in the packages. It is loaded when it is first needed, and its size and SHA-256
have to be those of the [signed list](clients.md#the-signed-list) before anything is unpacked. It gets
its corrections with new versions of the app: see [clients.md](clients.md#the-engine-for-pages).

## The session

It is in the keychain of the system: the Credential Manager of Windows, the Keychain of macOS, the
Secret Service of Linux. There is one entry for each server. It is in no file of the app, and no log.

If the system has no such place, the app keeps the session only until it ends, and the person signs in
again the next time. It does not write it into a file instead.

`Token::reveal` is the only way to read it as text.

**Two ways to the network.** One client is for the server, knows the session and follows no redirects. The
other is for everything else, such as pictures and files of other sites. It never knows the session, and
says to nobody where it comes from.

An address with `http://` works after a warning, unless it is this computer: everybody on the way can
read along, passwords too.

## What comes from outside

- **Links in messages** go to the browser of the system, and only `https://`, `http://` and `mailto:`.
  Any other kind could start a program.
- **Links to the app** have two forms, for an invite and for a channel. They lead to a place and do nothing
  there: whoever follows an invite still has to accept it. One for another server is refused, because its
  code could belong to something else here.
- **Another start of the app** may only give a link, of at most 8 KiB, within 5 seconds.
- **Pictures** of other sites are loaded by the app itself, as a browser would, up to 32 MiB. So whoever
  runs the site sees the address of the reader.
- **Games that tell what they do** do so at the socket that Discord has for it. What is limited there is in
  [activity-presence.md](activity-presence.md#finding-out-what-somebody-does). Nothing goes to Discord.

## The keyboard

The app hears keys while another window is in front, or push to talk would not work. The system gives it all
of them on Windows, X11 and macOS. Only the chosen ones leave the module that listens
(`crates/platform/src/keys/`): the others are compared and forgotten, never kept, logged or sent. Without
chosen keys nothing listens. It never takes a key away from another program.

On Wayland the desktop tells only about the keys that the person gave to the app there.

## New versions

A new version is only installed if it is in a list that was signed with the key of the project, which
only the release job of GitHub Actions gets. What that protects from, and what it does not, is in [clients.md](clients.md#new-versions-of-the-app).

**The packages have no certificate** of Microsoft or Apple. So the system cannot say who made them:

- Windows warns when somebody starts the setup for the first time.
- macOS refuses to open the app until the person allows it in its settings. The signature it has
  (`codesign --sign -`) names nobody. That is also why the app does not replace itself there.
- The packages for Linux are not signed, and there is no repository of packages.

Whoever wants to be sure compares the file with the SHA-256 in `veyvox-update.json` of the release.

## What is written down

- `crash.json` has the text of an error only if it is a constant of the source code: any other could have a
  message, an address or a session in it. Nobody sends it anywhere.
- Drafts and settings are in the folder of the app, readable for whoever can read the files of the person.
- What the app takes over from the one before 1.19 is read from a copy of its files and not logged.

## In the code

- `unsafe` is forbidden except in the crates at the edge, where every block says why it is right.
- The scans in [security-scanning.md](security-scanning.md) look at what the programs are built from. Chromium
  and WebRTC are fixed versions with a digest (`crates/package/src/downloads.rs`).
- `cargo test -p veyvox-embed --test engine -- --ignored` plays a game that tries what it may not do.

## What there is no more

The app before 1.19 was a web page in Electron. With it went what protected that: the settings of its web
views, its fuses and `asar` archive, the checks of who sent a message over its bridge, the rule against leaving the
page, and the question of who may list the windows. None of it has to be configured any more, and
`latest*.yml` in a release are only there so that installed old apps find the new one
([clients.md](clients.md#taking-the-place-of-the-electron-app)).
