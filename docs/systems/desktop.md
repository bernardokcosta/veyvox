# The app for computers

What the app for Windows, macOS and Linux does that a browser cannot. How it is built, updated and
packaged is in [clients.md](clients.md), and what it trusts in [desktop-security.md](desktop-security.md).

## Where it is

| Path | What |
|---|---|
| `crates/desktop/src/shell/` | the window: showing, hiding, its place, keys for editing |
| `crates/desktop/src/system/` | what connects the page with `crates/platform`: tray, keys, start with the computer |
| `crates/desktop/src/computer.rs` | the trait `Host` for a computer: files, links, clipboard, dialogs |
| `crates/desktop/src/update/`, `recovery/` | new versions, and what follows when the app fails |
| `crates/platform/` | what belongs to each system |
| `crates/activity/` | games and media that run here |
| `crates/ui/src/windows/settings/` | the pages of the settings |

## Window

- It opens at 1280 × 800 the first time and is never smaller than 940 × 500. Its place is written
  300 ms after it stopped moving, and used again only if at least 48 pixels of it would be on a screen.
- Closing hides it. A window that fills the screen on macOS leaves that first: hidden like that it
  would leave a black screen behind.
- Another start of the app brings the first one to the front and gives it its link.
- The app draws the bar on top (`crates/ui/src/bar.rs`): the name of the space or conversation in the
  middle, and on Windows and Linux the buttons at the right. macOS puts its own three buttons on it, at
  the left. There is none while something fills the screen, in a browser, and on a phone.
- A press on the bar moves the window, a double click maximizes it, and a right click opens the menu of
  the system where it has one for that (not on X11 and macOS).
- Without a frame of the system the app finds the edges by itself: 5 pixels at each side, and 12 along
  them at the corners (`crates/desktop/src/shell/grip.rs`). macOS does that itself.
- Windows 11 does not show its suggestions for the place of a window over the button that maximizes. The
  keys for them and dragging to an edge of the screen work.
- What fills the screen covers the taskbar too, also in a window that was maximized before. On Windows
  `crates/platform/src/system/windows/frame.rs` sees to that: winit keeps a maximized window out of the
  taskbar even then.
- The window that appears when the app failed has the bar of the system: it has to work without the app.

## Tray

A click on the icon shows the window or hides it. On macOS the icon opens its menu, as all do there.

| Line of the menu | When |
|---|---|
| Show Veyvox, Hide | always |
| The update: check, checking, failed, downloading, "Restart to Install Update", or a link to the page with the releases | not where something else brings new versions (Flatpak) |
| Change Instance, Source code (AGPL) | always |
| Quit | always |

"Source code" opens the address that the server gives (`source_code_url`), because its code can
differ, and the page of the project without one.

macOS also has the menu bar that every app has there. Its Edit lines press the keys they show, so
that there is one way to copy.

Some desktops of Linux have no place for icons. Only a log says so: another start of the app then brings
back the window that was hidden.

The menus are in the language of the app.

## App badge

The number is the one that [clients.md](clients.md#who-is-told-about-what) counts. macOS writes it on
the Dock, and docks on Linux that know the interface of Unity do the same. Windows has room for a dot
over the icon in the taskbar; its number is only read aloud.

## Starting with the computer

Two switches in the settings: open at login, and start with only the icon. The second counts only with
the first, and is on unless somebody turns it off.

The system is asked how it is, every time: it can be changed there too, as in the Task Manager of
Windows. `autostart.json` keeps only what a system has no place for. An entry of an older version is
corrected at the start, and one that somebody turned off stays off.

The switches are not there where the app cannot start itself: in Flatpak, on macOS before version 13,
and in a build for macOS without a bundle.

## Keys

Six things have keys: mute, deafen, push to talk, camera, screen share (opens the choice of what to
share, or stops), and leaving the call. All of them work only during a call.

**Choosing.** Somebody presses what they want. It is taken 300 ms after the last key is up, so that a
combination can be let go of one by one; a button of the mouse is taken at once.

- Of the mouse the wheel and the two buttons at the side can be chosen, alone or with keys. The left
  and right ones cannot.
- Shift, Ctrl, Alt and the like alone are nothing. Escape keeps what was there.
- One combination for one thing: the page asks before it takes it from another.
- While somebody chooses, keys do nothing in the call.

**Push to talk.** With a key for it the microphone is on only while that is held. The exception is the
channel for people who went away, where nobody is heard anyway.

**Where they are heard** depends on the system ([clients.md](clients.md#keys-in-every-window)):

| | |
|---|---|
| Windows, Linux with X11 | in every window |
| macOS | in every window once the app is allowed to under Accessibility. The page has a button for it, and looks again when somebody comes back to the window |
| Wayland | the desktop has the keys and shows its own dialog. The page shows what the desktop gave |
| the system says nothing | only while the window is in front. Letters do nothing while somebody writes, and a held key is let go when the window loses the front |

A game or a player that has the keyboard gives back only the keys for mute, deafen and push to talk.
All others belong to the game.

Two more need nothing chosen: Ctrl or Cmd with `+`, `-` and `0` change the size of everything, and
Escape closes what lies on top. The keys of the soundboard ([soundboard.md](soundboard.md)) work while
nobody writes and no window is open.

## Notifications

Which messages have one is in [sounds.md](sounds.md), and the rules of this device in
[clients.md](clients.md#who-is-told-about-what).

- There is one for a message, a request to be friends, a call that comes in, and a new version.
- The title is who writes and where. The text has at most 100 letters, without the signs of Markdown.
- A click brings the window to the front and opens the conversation, the friends or the update. The
  last 100 that nobody clicked are remembered for that.
- They have no sound of the system: the app plays its own.
- The app does not take them away when a message is read. How long they stay is up to the system.
- The settings have a switch for this device, a button that shows one to try, and the reason if the
  system shows none. macOS asks for permission with the first one.

## Links

A link in a message opens in the browser of the system. Only `https://`, `http://` and `mailto:` are
passed on: any other kind can start a program. What `veyvox://` links do is in
[clients.md](clients.md#what-comes-from-outside).

## Interface scale

50 to 250 % in steps of 25, in the settings under Appearance or with the keys above. It belongs to the
device and counts before anybody signs in.

It never makes the page so narrow that the columns have no room: at least 768 pixels of it fit into the
window. In a window that is too small for the chosen size everything is smaller, until it is large enough
again.

The app follows the system in wanting less motion and less transparency. It looks again when somebody
comes back to the window. See [design-system.md](design-system.md#less-motion-and-less-transparency).

## Sharing a screen

How the picture and the sound are sent is in [voice.md](voice.md).

The window has all screens and windows with a small picture of each. Windows can be searched by their
title. To choose one only shows it here, as the others would see it; it is sent with "Start", or with a
double click. So nobody shows the wrong window by one click. What was shared last, or the only screen,
is chosen already. Closing the window ends the capture.

Where the system has its own dialog for this, as with Wayland, the app cannot know what there is: a button
opens that dialog, and the picture that it gives is shown first here too.

**Sound of the computer.** What Veyvox itself plays is left out, with everything it started, so that
nobody in the call hears themself.

| System | How |
|---|---|
| Windows | what all programs play except this one. Older versions than the Windows 10 of 2020 cannot, and share no sound |
| macOS | a tap of the system, from 14.4 on |
| Linux | the streams of all other programs, added together |

If the sound cannot be had the picture is shared without it, and the call says so.

On Windows the app asks for no border around what is captured, which older versions draw anyway.

## What somebody does

Games and media that run here are told to others while the switch under Privacy is on. How they are
found is in [activity-presence.md](activity-presence.md#finding-out-what-somebody-does). The page of
the settings below that switch can

- put games in an order: the first one that runs is shown first;
- give one another name, or hide it;
- add a program that is on no list, also one that runs with Wine.

These choices are kept on the device for each server and account. At most 30 games can be added by hand.

NetEase Cloud Music tells Windows what plays only after a setting of its own is on. If it runs and says
nothing, a card explains that once.

## Files

- **Saving** asks for the place every time, in the dialog of the system. Four files are loaded at once
  and the others wait.
- The button with the arrow in the header has all of them: pause, go on, stop, try again. They are
  written down in `transfers.json`, and go on after the next start.
- Stopping one deletes what was loaded of it.
- **Sending** works by choosing, dropping files on a conversation, and pasting. A picture is taken from the
  clipboard only if there is no text beside it: a table of an office program has both.
- A picture in the chat can be copied.

## Settings of the app

The page "Desktop" has the switches for the start, the version with the state of its update, and the
server with a button to change it. In a browser the same page offers the app for each system, the own one
first. On Android it is the page "Android" ([mobile-native.md](mobile-native.md)).

**Changing the server** signs nobody out. Every server has a session of its own, and whoever goes back is
still signed in. The choice can be left without choosing.

## Files of the app

They are in `Veyvox` in the folder for settings of the system, on macOS in
`io.github.bernardokcosta.veyvox`. Every kind has one JSON file, which is written beside the old one and
then takes its name, so a loss of power leaves one of the two. The session is not among them
([desktop-security.md](desktop-security.md#the-session)).

`VEYVOX_DESKTOP_DATA` names another folder. The app is then another one for the system too: it runs beside the
real one, has sessions of its own and takes no links.

## The computer

- The app has a higher priority than others, so that a call goes on beside a game that takes everything.
- After sleep the connection is checked at once.
- The screen stays on while a game in the app asks for it.
