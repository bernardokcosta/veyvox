# ADR 0005: A process for each media worker

| | |
|---|---|
| Status | Accepted |
| Date | 2026-12-28 |

## Summary

`veyvox-media` runs each mediasoup worker in a process of its own and keeps them running itself. The strongest
reason: the core of mediasoup is C++ that ends its whole process when something is wrong, so with workers as
threads of one process, one fault interrupted every call of the instance.

How it works is in [voice.md](../systems/voice.md#workers).

## Context

A call lives in one worker of mediasoup, and an instance can run several (`MEDIA_WORKERS`). Up to 1.19.0-beta-1
all of them were threads of `veyvox-media`. When one ended, the program ended on purpose, the server started it
again, and everybody in every call connected anew.

- The Rust library of mediasoup starts a worker as a thread and tells when that thread **returns**, with
  `on_dead`. That covers few faults. Failed assertions in the C++ code call `abort()`, and an invalid memory
  access is a signal: both end the process, with all of its threads, before anything can be told.
- The same port must be free for the next worker. When a process ends the system closes its sockets, whatever
  state it was in.
- An instance is often one small machine. Compose runs one worker unless told otherwise.

## Decision

The program the server starts is a supervisor. It starts itself again as a worker for each port and talks to it
over standard input and output with the messages the server uses (`crates/link`, `crates/protocol/src/media.rs`).
It knows who is in which call, so it can move a call without asking the server. The server does not know that there
are workers; it only counts what the supervisor reports.

Keeping a program running, with growing waits, was already there for `veyvox-media` and `veyvox-play`. It moved
from the server to `crates/link` and now serves both.

## Alternatives considered

- **Start the thread again in the same process**, from `on_dead`. Less to run, but it only helps with the few
  faults that let the thread return. The common ones would still end every call.
- **Let the server run one `veyvox-media` for each worker.** One process less, and the server knows who is in a
  call anyway. But the server would have to know about workers, balance them and move calls, and
  `veyvox-media` would stop being one program with one state that can be tested alone.
- **Tell the client which connections to repair**, with new messages. Not needed: `ready` already means that
  everything from before is gone, and clients of 1.19.0-beta-1 handle it.

## Consequences

- A fault interrupts the calls of one worker. With another worker they go on at once, with a single one after about
  a second.
- One process more for each worker. At rest all of them together need 21 MiB with one worker, 28 with two and 43 with
  four. The single process of 1.19.0-beta-1 needed 26, 27 and 29 (Linux, release builds, shared memory counted once).
- What is said about a call passes one more process. Sound and pictures do not: they go directly to the port of the
  worker.
- A worker that hangs without ending is noticed after 15 seconds at most if it is mediasoup that hangs, and otherwise
  once it no longer takes what it is told.
- If the supervisor is killed in Docker, its workers end but stay in the list of processes until the container
  restarts, because the server is the first process there and only waits for programs it started itself. They hold
  no memory and no port. `init: true` in Compose would need the right to send signals to every process.
- Who is in which call is known in three places: the server decides it, the supervisor keeps it to move calls, a worker
  keeps it to carry them. Each only learns it from the one before.
