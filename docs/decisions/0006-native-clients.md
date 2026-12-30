# ADR 0006: Clients in Rust, starting with the computer

| | |
|---|---|
| Status | Accepted |
| Date | 2026-12-28 |

## Summary

The clients are written again in Rust, once for every platform. The app for Windows, Linux and macOS comes first and
replaces the Electron shell; the browser and Android follow, and then `packages/` goes. The interface is written in
Dioxus and drawn on the graphics card, calls run on libwebrtc in a process of their own, and an app no longer has to
have the version of its server.

## Context

- The desktop app is an Electron shell of about 13,000 lines around the web client that the server delivers. Every
  window is a browser.
- The rules of the server exist a second time in TypeScript, because the clients show what the server decides.
- Encoding a shared screen is left to what the browser offers, and Veyvox cannot choose or repair it.
- [ADR 0004](0004-rust-server.md) relies on server and client always having the same version. An installed native app
  updates by itself, and somebody's server may stay behind for months.

## Decision

### One interface, in Dioxus

In the browser it becomes elements of the page. On the computer Blitz lays out the same HTML and CSS and Skia draws it.
The stylesheet of today can be used, which is what makes an exact copy possible.

The conversation screen was drawn both ways and compared with the web client, on one Windows computer with a Radeon
RX 6700 XT. Notices that lay over the screen are left out of the comparison:

| | Dioxus with Blitz and Skia | GPUI 0.3 |
|---|---|---|
| Pixels that differ from the web client | **1.7 %**, with its own HTML and CSS, after our corrections | 11.4 %, written by hand, first version |
| Memory | 188 to 294 MB, by window and page | **55 MB** |
| Processor while nothing happens | 0 with OpenGL | 12 to 39 ms a second |
| Frosted glass, letter spacing | yes | no |

The same components ran in Chrome as WebAssembly. A list of 10,000 messages scrolled with 1.9 ms of work a frame; code, styles
and fonts together were 670 KB compressed. That was one screen, so it says little about the size of a whole client.

What it costs is that Blitz is a beta. We keep a pinned copy with our corrections and offer them upstream. So far these are
placeholders, where the candidates of an input method open, the height of lines with boxes in them, and the round corners of
frosted glass.

### Calls on libwebrtc, encoders of our own

The client speaks the `voice_media` protocol of today; the server does not change for it. A prototype took part in a
call through `veyvox-media` together with the web client, with sound in both directions.

libwebrtc without Chromium has no encoder for most graphics cards on Windows. In software a picture of 1080p took 20 to
27 ms, and 60 a second were not reached. With Media Foundation, from a texture that never leaves the card:

| RX 6700 XT, 5 seconds, one run | From picture to packet, p50 / p99 | Processor |
|---|---|---|
| H.264 1080p60 | 6.6 / 8.5 ms | 91 ms a second |
| H.264 2160p60 | 13.7 / 17.5 ms | 113 ms a second |
| HEVC 1080p60 | 5.3 / 6.2 ms | 72 ms a second |

Encoded packets go into libwebrtc through its way for encoded frames, which also tells us when a key frame is needed and
how much the network carries. So no fork of WebRTC is needed.

### Programs that fail alone

`veyvox-call` has the calls and `veyvox-embed` the web engine for games and players. A graphics driver that breaks ends
a call for a moment and not the app. Pictures reach the window as shared textures: 1080p60 from another process behind
a panel of glass cost the window 184 ms of processor a second.

### Versions that differ

1. `/instance/info` says the number of the protocol.
2. The app knows the current protocol and those before it, within a window. The server only speaks its own.
3. If the server is too new, the app updates. If it is too old, the app says so and offers the browser.
4. Messages of each version are kept as tests.
5. Fields and events that are not known are ignored.

This replaces the sentence of ADR 0004 that server and client always have the same version.

## Alternatives considered

- **Keep Electron.** No work, and every limit above stays.
- **GPUI everywhere.** The lightest and used in production, but without frosted glass and letter spacing in 0.3, and a
  browser would show a canvas instead of a page. It is what we change to if Blitz does not hold up: only the screens
  are written again.
- **Tauri.** The engine for calls would be another one on each system.
- **Slint.** Its free licences are GPL, or one that is not an ordinary free licence.
- **`str0m` and parts of our own for calls.** Echo, jitter and bandwidth would have to be made as good as WebRTC first.

## Consequences

- `packages/` stays until its last user is gone. Electron gets security fixes only, until the native app replaces it.
- Until the browser and Android have changed, a feature with a screen is written twice.
- `client`, `call` and `ui` compile for WebAssembly from the first day, checked in CI, so that they serve all platforms.
- `unsafe` stays forbidden except in the crates that talk to a graphics card, libwebrtc or a system.
- Building needs Python for the style engine, and on Windows the static C runtime and short paths for libwebrtc.
- Games and players still need a web engine. It is loaded when somebody opens the first one.

## Not known yet

Everything here was measured on one computer, with prototypes. Direct3D 12 and Vulkan kept one core busy there while nothing happened, in a
thread of the driver, so OpenGL is used on it. NVIDIA, Intel, Linux, macOS, arm64, input methods and screen readers
are to be tested before a release. Scrolling cost about 8 ms of processor per frame, which is enough for 60 Hz and not
yet for 144.
