# Layout for phones and fingers

How the interface looks on a phone, and what is different wherever a finger is used instead of a mouse. The
[Android app](mobile-native.md) and the browser of a phone show the same, and so does a narrow window on a
computer. What the screens show is drawn by the same components as the columns of a large window; here is only
how they are put together.

## Where it is

| Path in `crates/ui/src` | What |
|---|---|
| `layout.rs` | which of the two shapes there is, and whether there is a finger |
| `pocket/trail.rs` | which screens are open, one above the other: rules without drawing |
| `pocket/mod.rs`, `stack.rs`, `tabs.rs`, `header.rs` | the frame around the screens |
| `pocket/*.rs` | the screens |
| `layers/sheet.rs`, `pull.rs` | what comes up from the lower edge |
| `../styles/touch.css`, `base.css` | sizes for fingers |

In a browser, `crates/web/src/browser/` has what the engine of the apps does by itself: `history.rs` (going back),
`keyboard.rs`, and `touch.rs` (long presses and dragging).

## Two questions

**Is there room for columns?** If not, one screen is shown at a time (`Layout::is_pocket`,
`data-viewport="mobile"`). That is so if one of these is true:

- the page is narrower than 768 of its own pixels;
- the window is narrower than 600 pixels, however small everything in it is shown;
- the shorter side of the screen has less than 600 pixels. A phone on its side is wide enough for columns,
  and much too low.

**Is there a finger?** `data-touch` is there while a finger is what the device is used with. A browser says so, and
one on Android with a touch screen always counts: a phone with a pen claims to have a mouse. The Android app always
has it.

They are separate: **a tablet has columns and fingers**. What a finger needs is in
[design-system.md](design-system.md#touch).

A window can change from one shape to the other at any time, by its size or by the
[scale](design-system.md#interface-scale). The place in the app stays, and so does the call.

## Screens

At the bottom are three screens with tabs: spaces, conversations and you. Everything else lies above them.

| Screen (`Step`) | What |
|---|---|
| `Talk` | a channel or a conversation. A voice channel opens a sheet first, see [the call](#the-call) |
| `Friends`, `Bookmarks` | |
| `Settings`, `Setting` | the list of the settings, and one page of them |
| `Instance` | one part of the settings of the server |
| `Members`, `Group` | who is in a space, and a group with what can be changed about it |
| `Call` | the call |

- The tabs are only seen at the bottom. A tab closes everything above it.
- `Trail` and the place in the app (`Place`) say the same thing in two ways. Whichever changed is right: a click on
  a notification opens a screen, and going back changes the place.
- A screen whose space, channel or group is gone is closed, with all that was opened from it.
- What is a window on a computer and a screen here (settings, a group, bookmarks) can be opened the same way from
  everywhere: the window is closed and the screens for it are opened.
- A new screen comes in from the right in 180 ms, and goes out there in 200. Screens below the one on top stay as
  they are, with their place in every list, and are not drawn.

### Tabs

| Tab | What it shows |
|---|---|
| Spaces | a dot if a space has something new |
| Conversations | how many are unread, at most 99+ |
| You | a dot if somebody wants to be friends (how many stands at **Friends** there), or if there is a new version of the server for an admin |

### Spaces

At the left is the strip with conversations, spaces, folders and "+", beside it the channels of the open space.
A folder opens as a sheet, where its name and colour can be changed. "+" opens the same window as on a computer
(`windows/space_forms/add_space.rs`). Categories without channels are not shown.
The name of the open space above its channels opens the same menu as on a computer, as a sheet.

### A conversation

The header has the way back, the files that are loading, the pinned messages, the call (in conversations) and the
members. **There is no search in a conversation here.** The list is the one of [message-list.md](message-list.md).

A tap on somebody opens the whole profile. The small card next to a name has no room on a phone.

## Going back

The button of the phone, or that of the browser, closes one thing: the layer on top, then what fills the screen in a call,
then the screen on top. The arrow in the header closes the screen, and so does a finger that begins within 20 pixels of the
left edge and goes more than 50 to the right. If it goes more up or down than sideways it scrolls.

- **Android** asks the page how much there is to close (`Host::set_depth`), and leaves the app if there is nothing.
- **A browser** needs an entry in its history for each open thing, or going back would leave the page. `history.rs`
  keeps as many as the page says, and removes them when something is closed in another way. An entry has only a number
  (`depth`); its address is that of the place. What did not close within 400 ms gets its entry again. Going forward to
  something that was closed does nothing.

## Sheets

A menu, a picker for emojis, a folder and a small choice come up from the lower edge (`Sheet`).

- They close with a tap beside them, by going back, and by pulling them down.
- Only the upper part can be pulled, so that a list in the sheet can scroll. A finger has to move 6 pixels before
  anything happens. The sheet goes if it is let go more than 100 pixels down, or faster than half a pixel per
  millisecond after 16.
- A sheet leaves at least 48 pixels free at the top. One with lists of its own is 60 % high (`Room::Half`), and what is
  behind it is less dark.
- A dialog is a sheet too, or the whole screen if it has much in it (`OnPhone`).
- A menu inside a menu takes its place, and going back returns to the first one.

A question before something is done ("Delete?") is in the middle, as in a large window.

## Fingers

- **A long press** opens the menu of what is below, as the right button does. Browsers of phones say so by themselves,
  except on an iPhone: there `touch.rs` does it after 550 ms if the finger moved less than 10 pixels. The tap at its end
  does nothing. In a field it selects text.
- **Dragging** works where something has `data-drag`: that does not scroll the page.
- **The field to write in does not get the focus by itself** when a conversation opens. The keyboard would cover what
  somebody came to read.

## The keyboard of the screen

Some browsers make the page smaller for it, others only cover it, and say so late. Two things are asked for this reason
(`ScreenKeyboard`): how much of the page can still be seen, and whether somebody writes. In a browser the first one is
looked at for 600 ms after a field gets or loses the focus, because not every browser says when the keyboard is up.

What is covered is in `--keyboard`, which is 0 where the page got smaller. The screens end above it, and so do sheets,
dialogs and short messages. Nobody else has to think about it.

**The field to write in** floats over the messages, as in a large window. Its distance from the lower edge is

| | |
|---|---|
| nobody writes | 6 pixels, and the edge of the system (`--safe-bottom`) |
| somebody writes, and the page got smaller | 4 pixels |
| somebody writes, and the keyboard covers the page | 0, as the page ends there |
| a large window | 12 pixels |

How the last message stays above the field is in [message-list.md](message-list.md#holding-still). The list of people to
mention is as wide as the screen.

Fields have letters of at least 16 pixels, or Safari on an iPhone enlarges the page
([design-system.md](design-system.md#fields)).

## Edges of the screen

`--safe-top` and `--safe-bottom` are what the system keeps for itself in a browser: the clock, the camera, the line at
the bottom. The frame leaves the upper one free, and whatever lies at the lower edge the other. In the Android app both are
0: the page is only drawn between the bars.

Short messages (`Toast`) stand above whatever is at the lower edge: 56 pixels for the tabs, 64 for the bar of a call and
72 for the buttons on its screen. They stand above the keyboard too.

## The call

- **Before a voice channel** comes a sheet (`JoinSheet`): who is there, the own camera as a try, and whether the
  microphone is on from the beginning. If somebody is in another call it says so.
- **The bar** is above the tabs and at the lower edge of every other screen: where the call is, how it goes, microphone,
  sound, leave. A tap on it opens the call. It is not there on the screen of the call itself.
- **The screen of the call** is always dark. It has everybody as tiles, and closes by itself when the call ends. At the top
  are the connection, showing only who has a picture, and the members. At the bottom are up to seven buttons that fit side by
  side on 320 pixels: microphone, sound, camera, screen, soundboard, games, leave. While the camera is on, a button above them changes to the next
  one.
- **Somebody's screen** is large by itself, once, until the person chooses something else. The own one never is: it would show
  itself without end.
- **Without the microphone** somebody can listen, and a line offers to ask for it again. A browser asks only after a tap.
- **A game** can have the whole screen. Three buttons of our own stay above it, and no game can leave them out:
  microphone, back to the call, leave the game.
- A screen is shared with one button (`ShareSheet`): the phone asks what to share. See
  [mobile-native.md](mobile-native.md#calls).

How calls work is in [voice.md](voice.md).

## Settings

They are a list and not tabs. "Keybinds" is not there under a finger and in browsers. An admin has the parts of the
server as a second list, and what a page keeps at its lower edge, such as "Save", stays there
above the keyboard.
