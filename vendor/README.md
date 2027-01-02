# Libraries that Veyvox changes

Copies of released crates with changes that Veyvox needs. `[patch.crates-io]` in the
`Cargo.toml` of the repository puts them in the place of the originals, so that everything
that uses them, Dioxus included, gets the same one. Each keeps its own licence, which its
`Cargo.toml` names.

| Folder | From | Licence |
| --- | --- | --- |
| `blitz-dom`, `blitz-paint`, `blitz-shell` | [Blitz](https://github.com/DioxusLabs/blitz) 0.3.0-beta.6 | MIT or Apache-2.0 |
| `anyrender_skia` | [anyrender](https://github.com/DioxusLabs/anyrender) 0.13.1 | MIT or Apache-2.0 |
| `libwebrtc` | [LiveKit's Rust SDKs](https://github.com/livekit/rust-sdks) 0.5.2 | Apache-2.0 |
| `webrtc-sys` | the same, 0.4.2 | Apache-2.0, see its `NOTICE.md` for what it links |
| `mediasoup`, `mediasoup-sys`, `mediasoup-types` | [mediasoup](https://github.com/versatica/mediasoup) for Rust, 1.0.0 | ISC |

What a change is for is said where it is, mostly after the word `Veyvox:`. To see all of
them, compare a folder with the crate of the same version:

```bash
diff -ru ~/.cargo/registry/src/index.crates.io-*/blitz-dom-0.3.0-beta.6 vendor/blitz-dom
```

The folder of the original is there after `cargo fetch` in any project that uses it without
the patch.

## What is different

### blitz-dom

- **Hovering**: what comes to lie under a pointer that rests, because something moved, is told
  so. A node that is gone is not told that it was left.
- **Focus**: a click focuses the nearest thing around it that can have it, `tabindex="-1"` only
  leaves the order of the Tab key, and `:focus-visible` knows whether the keyboard was used.
- **Text fields**: placeholders in the style of `::placeholder`, passwords as dots of which no
  copy gives the text away, the value of a `textarea`, and where the caret is, for the
  candidates of an input method.
- **Undo and redo** in text fields (`node/history.rs`). The second button of the mouse keeps what is
  selected, and a finger that rests on a word of a field selects it.
- **Selecting** (`selecting.rs`) follows the pointer wherever it goes, also in a field, and not only
  over text. In an element with `data-selects-around` it can begin beside the text. What has
  `user-select: none` stays out, and a copy has a line for each block.
- **`::selection`** colours what is behind selected text.
- **Keys on macOS** act once in a text field: as the command that the system makes of them, or,
  if that says nothing, as the key. Blitz did both.
- **`text-overflow: ellipsis`**, the height of a line with flex boxes in it.
- **Lists that hold still** while something is added above what is seen (`scroll_anchor.rs`),
  asked for with the attribute `data-scroll-anchor`.
- **Clipping**: a child with a `z-index` is cut off by the boxes that scroll, for the eye
  and for the pointer.
- **Code on Android** has letters of one width.
- **What a screen reader finds** (`accessibility.rs`): only what says something, each with its
  place, state and actions, lines of text as one, and nothing behind a dialog. It hears of
  scrolling too. Blitz gives every node a name and no more.
- An element that scrolls keeps its place: `get_client_bounding_rect` took away how far.
- **A tap** also tells `mousedown` and `mouseup`, as in browsers.
- **Animations**: `is_lively` tells whether every frame counts. What takes 1.5 seconds or
  more and never stops does not.

### blitz-paint

- Boxes end between pixels of the screen, so a thin line stays on a screen with a density such
  as 2.625.
- Boxes of inline elements: background, border, padding and round corners, over several lines.
  Nothing around a line is painted again as one of them.
- `backdrop-filter` with round corners, below opacity and in isolated elements.
- Children with a `z-index` are cut off, see above.
- Behind a page is the colour of the innermost element that covers it, not only that of `html`
  and `body`.
- No seams at the edges of gradients and of shadows without a size.

### blitz-shell

- **Fingers** (`touch.rs`): one that rests opens the context menu, and one that begins on
  something with `data-drag` moves it instead of scrolling.
- Slow animations that never stop are drawn 30 times a second, and not at all while nobody
  works with the window.
- A window that starts hidden stays hidden on Wayland.
- The page goes on while Android has taken away what it is drawn on. Widgets hear of that as
  long as the context of the graphics card is still there.
- What somebody asks for who uses a screen reader is done, and Android can have one
  (`set_screen_reader`), with a frame around what it reads.
- No shortcuts of its own for zooming and debugging.
- Text can be copied and pasted by somebody else than winit (`TextClipboard`): Windows lets only one
  at a time look at what was copied.
- A key writes what the system says that it writes: an accent followed by a space, by itself or by
  a letter that cannot have it is not lost.
- The place of the caret is told to input methods that did not ask for it.

### anyrender_skia

- Pictures of videos that stay on the graphics card (`picture.rs`).
- On graphics cards of AMD OpenGL is tried before Direct3D 12, whose driver keeps a core of the
  processor busy while nothing is drawn.
- A window of Android can be transparent with Vulkan.
- Drawing with the processor can be asked for, for a driver that fails after the start.

### libwebrtc and webrtc-sys

- **Codecs from outside** (`external_codec`): the hardware encoders and decoders of
  `veyvox-video`. One that keeps to the bitrate by itself can say so (`holds_rate`), and WebRTC
  leaves out no picture of it.
- **Its own encoders** (`builtin_encoder`), for films that are made lighter where no graphics card
  does it: OpenH264, and VideoToolbox on macOS.
- **Films** (`media_file`): the FFmpeg that is in libwebrtc opens files for the player. Its
  symbols have other names on Linux, so that no FFmpeg of the system gets in the way. On macOS it
  knows neither H.264 nor AAC, which the system decodes there (`media_decoders_mac.cpp`).
- Pictures that lie on the graphics card, and one audio device that the app fills itself.
- On Android nothing of it is written in Java: `veyvox-video` and `veyvox-audio` do that part.
- Neither `jetson` nor `nvidia`: `veyvox-video` does that for every graphics card.

### mediasoup

- **H.265**: it is among what can be forwarded, and a full picture is found in its packets
  (`mediasoup-sys/include/RTC/RTP/Codecs/H265.hpp`), so that somebody can begin to watch and
  change between the two sizes. Nothing else is changed, except that two examples in the
  documentation have no key in them, which the search for secrets took for a real one. See
  `docs/decisions/0010-h265-for-shares.md`.

## Taking a newer version

1. Put the new release beside the old one, and look at the difference between the two.
2. Apply our difference to the new one. Many of the changes are bugs of a beta: see first
   whether they were fixed.
3. `cargo test -p blitz-dom -p blitz-paint -p blitz-shell -p veyvox-ui`, and look at the
   app. See `docs/systems/clients.md` for how to do that without a window. For mediasoup it is
   `cargo test -p veyvox-media`, on Linux. Once mediasoup knows H.265 itself its three folders
   can go.
