# ADR 0004: The server in Rust

| | |
|---|---|
| Status | Accepted |
| Date | 2026-12-27 |

[ADR 0006](0006-native-clients.md) replaces what is said here about the clients: they are in Rust as well, use the
types of `crates/protocol` themselves, and an installed app can have another version than its server.

## Summary

The server is written in Rust, with an architecture chosen again rather than translated, and replaces the
TypeScript server in one release. Voice and real-time games get programs of their own next to it, on
mediasoup and on QUIC. The strongest reason: one thread was shared between chat, files and games, and games
had no path through the server that survives a network which loses packets.

How it is built is in [server.md](../systems/server.md).

## Context

The server of 1.x was about 36,500 lines of TypeScript in one Node process, with SQLite, about 220 routes and
one WebSocket. Media went through LiveKit, a separate server in Go. Games ran as JavaScript in a child process.

- A backup, a search or a picture held up every conversation, because they shared the thread.
- Sending a message worked over HTTP and over the WebSocket, with the checks written twice. A route could
  forget to announce what it did.
- A client that lost its connection for a second loaded everything again.
- Real-time games connected players directly, which shows them each other's IP address, or went through the
  call. With 2 % loss the call left gaps of about a second.
- An instance is often one small machine run by one person. Whatever is built has to fit on it and be easy to
  install.

What other people depend on has to survive: accounts, messages, files and settings; sign-ins and push
subscriptions; bots and webhooks, whose programs we do not control; and the installed desktop and Android
apps, which are shells around the web client **that the server delivers**. So server and client always have the
same version, and the wire format can change in one release.

## Decision

**The architecture of the server comes first.** Where a better server needs another client, the client changes.

### One server, two helpers

`veyvox` decides everything and alone has the data. `veyvox-media` carries calls and `veyvox-play` real-time
games. They are separate programs because a match must not wait for a backup, because one of them failing should
not end the chat, and because their ports face the internet directly: they know no secrets and have no database.
They are not services to install. The server starts them itself and talks to them over their standard input.

### One way to do each thing

- Every way in calls the same service. The service checks, writes, and tells people, after the commit and in the
  order of commits.
- One thread writes and changes share transactions. What is asked all the time, such as who may see a channel,
  is in memory and follows the commits.
- An event is encoded once for everybody who gets it.
- A broken connection resumes: the server keeps what was missed for a minute.
- Unread messages are counted by the client. The server counts when a session starts and when asked, not for
  every reader of every message.
- Every queue has a size.

### SQLite, with ids as integers

One machine and one writer is what SQLite is good at, and a backup is one file. Ids were text. As integers they
are smaller and faster:

| 300,000 messages in 200 channels | Text | Integer |
|---|---|---|
| File size | 60.2 MB | **35.6 MB** |
| Inserts a second, in one transaction | 163,000 to 172,000 | **229,000 to 256,000** |
| Reading 50 messages, p50 | 228 to 229 µs | **191 to 196 µs** |
| Reading 50 messages, p99 | 489 to 490 µs | **363 to 378 µs** |

Two runs each on one Windows computer, one table with one index, through the Node driver.

The migrations start again from one clean schema. A database of 1.18.7 is converted once into a new file, and the
old one is never changed ([database.md](../systems/database.md#from-veyvox-1x)).

### Real-time games over QUIC, 128 times a second

Six players, 25 to 37 ms of delay and 2 % loss in each direction:

| | Snapshots | Longest gap |
|---|---|---|
| Through LiveKit | 60 a second | about 1.1 s |
| QUIC, standard congestion control | 128 a second | 72 ms |
| QUIC, fixed send window | 128 a second | **26 ms** |

From a key press to the snapshot that shows it:

| | p50 | p95 | p99 | Worst |
|---|---|---|---|---|
| No network delay | 4.5 ms | 7.8 ms | 8.2 ms | 10 ms |
| Standard congestion control | 68 ms | 96 ms | 150 ms | 230 ms |
| Fixed send window | 65.5 ms | 74 ms | 77 ms | 81 ms |

About 62 ms of that is the simulated network. Measured with a prototype, on one Windows computer with a headless
Chrome, 20 seconds each, 420 bytes down and 48 up, without a game being calculated. The row of LiveKit is from
another run with another method: only the size of the gap can be compared.

- **WebTransport datagrams.** Nothing is sent again and nothing waits for a lost packet. A page in a browser has
  no plain UDP.
- **A fixed send window.** Losing a few packets is normal on Wi-Fi and does not make it smaller; only losing one in
  five does. That is safe because each connection is held to a small rate.
- **A port of its own, `7777/udp`.** Proxies such as Cloudflare do not forward this traffic, so the address for it
  can be another one, `GAME_PUBLIC_HOST`. That address becomes visible to players, as it is with voice.
- **No certificate to set up.** The server makes a short-lived one and gives its fingerprint to the client over the
  signed-in API.
- **A way out.** Where UDP is blocked, the same messages go over a WebSocket, which is worse but works.
- **Two ways to decide a match.** The computer of a player can calculate it and the server only passes messages on,
  or the rules run in `veyvox-play`. Only the second removes the advantage of the player who hosts, and the
  match that ends with their computer.
- **Players connect directly only if** the game asks for it, with `realtime.direct`, and an admin allowed it when
  installing. ([0011](0011-one-games-api.md) took this out.)

### One sandbox for games

What a game runs on the server is a WebAssembly module, without files, network or clock, and with a limit on memory
and time. A game in JavaScript is packed into one together with a small JavaScript engine. Going on with
JavaScript as it was would have kept Node on the server, or a second engine to secure. The price is that games of the
first plugin API have to be published again.

### mediasoup for calls

| | Written in | Licence | What it is | Left to write |
|---|---|---|---|---|
| **mediasoup** 1.0 | C++ core, official Rust library | ISC | A mature core | Joining, reconnecting, which picture each viewer gets |
| **LiveKit** 1.14 | Go | Apache-2.0 | A complete server | Nothing |
| **`str0m`** 0.26 | Rust | MIT or Apache-2.0 | A protocol library | The above, and forwarding, layers and repairing loss for each viewer |

- It lives in our server: nothing else to configure, our own permissions, full control over what each viewer gets.
- The hard parts are done: estimating bandwidth, layers, repairing loss.
- What LiveKit is best at, libraries for phones, is of no use here: the apps run the web client.
- One port for each worker instead of a range of 10,001.

What it costs:

- **No repeated audio (RED)**, which hides loss. Opus' own error correction and sending again take its place.
- **No relay (TURN).** Whoever cannot use UDP uses TCP on the same port. Networks that allow neither have no voice.
- **A call lives on one thread** of the core. Calls are spread over the threads.
- **Bots with sound** used a library of LiveKit. They now send Opus over the WebSocket they have.
- **A C++ core faces the internet**, and building it needs a C++ compiler and Python. It runs in its own process, and
  is only compiled for the image.

## Alternatives considered

- **Keep the routes, events and schema**, so that both servers are interchangeable. Safer to change over, but the new
  server would have inherited two ways to do each thing, text ids and a full reload after each lost connection, for
  clients that come with the server anyway.
- **Repair the TypeScript server.** It would have helped sooner, on a design where everything still shares a thread.
- **Microservices.** An instance is often one small machine run by one person.
- **Another database.** A second program to install and to back up, for what one writer does well.
- **WebRTC data channels for games.** They run on SCTP, whose wait of a second after some losses is the problem being
  solved.
- **A WebSocket for games.** It is TCP: one lost packet holds back the rest. It stays as the way out.
- **Other media servers.** Janus and PulseBeam are GPL and AGPL, which this project does not take in. `atm0s-media-server`,
  `rheomesh` and `webrtc-rs/sfu` were young or called themselves not ready. Jitsi needs Java. Galene does less than
  LiveKit. Media over QUIC would replace what browsers do for calls today.

## Consequences

- Chat, calls and games no longer hold each other up, and an installation is one image with one configuration.
- Contributors to the server need Rust. The rules in [AGENTS.md](../../AGENTS.md) and the lints of the workspace keep
  it plain: no `unsafe`, no panics, a type for each id.
- The server and the web client are in different languages. The types in `packages/shared` are written by hand and have
  to follow `crates/protocol`.
- What bots and webhooks rely on is kept: routes, events and tokens. Only the sound of voice bots changed.
- The answers of the permission rules of 1.x stay as a test, about 2,000 cases, because an instance that updates relies
  on them.
- Going back to 1.x means the old file, without what was written since.
- 128 ticks do not shorten the way to the server. For players far from it, only the prediction in the game helps.
