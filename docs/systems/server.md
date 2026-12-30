# The server

How the server is built, for somebody who is about to change it. Why it is built like this is in
[the decision](../decisions/0004-rust-server.md); each feature has a document of its own in this folder.

## The programs

```mermaid
flowchart LR
  clients["page in the browser, apps, bots"]
  clients -- "HTTPS and WebSocket" --> veyvox
  clients -- "WebRTC, UDP or TCP" --> media["veyvox-media: voice, camera, screen"]
  clients -- "QUIC, UDP" --> play["veyvox-play: real-time games"]
  veyvox <-- "veyvox-link" --> media
  veyvox <-- "veyvox-link" --> play
  veyvox --> data[("SQLite and uploads")]
```

`veyvox` is the server. It decides everything and has the only access to the data. The other two carry
media and game packets, know no accounts, and are started by it. Without them everything else works.

## The crates

| Crate | Holds | Uses |
|---|---|---|
| `domain` | the rules as pure functions: ids, permissions, mentions. No database, socket or clock | |
| `protocol` | what is said over HTTP, WebSocket and to the helper programs; error codes | `domain` |
| `store` | the database: one writer, several readers, migrations, conversion | `domain` |
| `services` | what Veyvox does, a module per feature, with its queries. No HTTP and no WebSocket | `store`, `protocol`, `domain` |
| `server` | the program `veyvox`: routes, sockets, configuration, jobs, helper programs | all above, `link` |
| `link` | how the programs talk to each other, and how one keeps another running | |
| `media` | the program `veyvox-media`, on mediasoup | `protocol`, `domain`, `link` |
| `play` | the program `veyvox-play` | `protocol`, `domain`, `link` |

Dependencies only point that way. If `services` seems to need a request, or `domain` a query, the
caller should read it and pass it on.

The other crates are the clients ([clients.md](clients.md)). They use `domain` and `protocol` as well, so a
rule or a message is written once for both sides.

## A request goes through

1. **Transport** (`server/src/http`, `server/src/ws`) checks the token and the limits, and parses the
   request into types. Nothing after it handles raw text.
2. **Service** (`services`) checks whether this person may do it, and refuses with an `ErrorCode`
   otherwise. It changes the database in `store.write(…)`, on the writer thread.
3. In the same closure it registers what follows once the change is stored: the facts change, and the hub
   tells people.
4. The transport writes the answer.

Deleting a category, shortened:

```rust
pub async fn delete_category(&self, user_id: UserId, id: CategoryId) -> Result<()> {
    let app = self.clone();
    self.store
        .write(move |write| {
            let space_id = space_of(write, id)?;
            app.space_with(user_id, space_id, Permissions::MANAGE_CHANNELS)?;
            write.execute("DELETE FROM channel_categories WHERE id = ?1", [id])?;

            let event = ServerEvent::CategoryDeleted { category_id: id, space_id };
            app.announce(write, Audience::Space(space_id), event);
            app.refresh_layout(write, space_id)
        })
        .await
}
```

HTTP and WebSocket call the same service, so there is one check and one event however something was asked.

### Writing

One thread writes, one change after another, and `Write::after_commit` runs in that order. That is why
events have the same order for everybody and never tell something that was not stored. `announce` uses it.
The rules for the closure are in [database.md](database.md#writing).

### Facts

Accounts, spaces with their roles, channels, overrides and members, conversations and friendships are in
memory (`services/src/facts`). Asking for a permission, or for everybody who sees a channel, costs no
query. Facts are read from the database at the start and again after each change. A reader has a snapshot
that does not change under it. Messages are not in memory.

Facts change after the commit, and several changes share one. So a closure that checks the facts may miss the
change right before it. Where that matters, which is wherever roles, members or owners change, the check
reads the space from the database with `space_in`.

### Telling people

`services/src/hub.rs` has every session. A service names an **audience**: a user, a space, a channel, a
conversation, somebody's acquaintances, everybody. Who that is gets looked up at the moment of telling, so
nobody hears about a channel they lost a moment before. An event is encoded once for all.

Each session has a bounded queue. A client that does not keep up is disconnected; it never uses up memory.
[websocket.md](websocket.md) has the rest.

### Errors

A service returns `Failure`: `Refused` with an `ErrorCode` for the client, or `Store` and `Broken`, which
the client sees as `internal_error` and the log in full. Nothing panics outside tests: the lints refuse
`unwrap`, `expect` and `panic!`. The form of an answer is in [api.md](api.md#refusals).

### Work that takes long

Async is for waiting. Passwords and pictures are worked on with `spawn_blocking`, with a limit on how
many at once. Queues and caches have a size.

## Helper programs

`veyvox` starts `veyvox-media` and `veyvox-play` and talks to them over their standard input and output:
four bytes of length, then JSON, at most 4 MiB (`crates/link`). The messages are in
`protocol/src/media.rs` and `protocol/src/play.rs`.

- One that ends is started again after half a second, then twice as long each time, up to 30 seconds. Matches
  in it are over; calls connect again; chat goes on.
- `veyvox-media` does the same with its own workers, one process for each port, so that a fault in the C++
  core interrupts only the calls of one of them ([voice.md](voice.md#workers)).
- They get no environment but `PATH`, `SystemRoot`, `TZ`, `RUST_LOG` and their own settings. The secret of
  the sign-ins and the path of the database are not among them: these programs face the internet with a
  port of their own.
- They end when their input closes, so none is left behind when the server dies.
- Whoever connects to one was let in by the server first: with a one-use ticket for games, or the
  parameters exchanged over the WebSocket for calls.

Voice is in [voice.md](voice.md), games in [games-platform.md](games-platform.md).

## Jobs

`server/src/jobs.rs` does what nobody asks for: old send keys, empty groups and expired uploads every hour,
files nobody refers to every day, room on the disk every 15 minutes, and backups at their interval. A job
that fails is logged and tried again at its next time.

## Configuration

Read once at the start from the environment, and from a `.env` file, into types
(`server/src/config.rs`). A value that makes no sense stops the start and says why. What an admin can change
while the server runs is in the database instead ([admin.md](admin.md)). The list is in
[deployment.md](deployment.md).

A variable `VEYVOX_X` is also read as `BACKSPACE_X`, the name it had in 1.x.

## Commands

| | |
|---|---|
| `veyvox` | run the server |
| `veyvox convert <old> <new>` | make a new database from one of 1.x ([database.md](database.md#from-veyvox-1x)) |
| `veyvox backup` | copy the database, also while the server runs |
| `veyvox health` | ask the server on this machine whether it is well |

## Tests

| Kind | Where | What it is for |
|---|---|---|
| Unit | next to the code | rules, parsing, limits |
| The whole server | `server/tests/api` | a feature as a client sees it: a real server, HTTP, WebSocket |
| Store | `store/tests` | what a write promises, converting a database of 1.x |
| Games | `play/tests` | real QUIC connections |
| Permission cases | `domain/tests` | about 2,000 cases with the answers of 1.x, in `fixtures/permissions.json` |

Most behaviour belongs into `server/tests/api`. `common.rs` starts a server on a free port with an empty
folder:

```rust
#[tokio::test]
async fn a_member_hears_of_a_message() {
    let server = TestServer::start().await;
    let alice = server.person("alice").await;
    let mut socket = alice.connect().await;
    …
    socket.wait_for("message_created").await;
}
```

- To show that something is **not** sent, use `drain`: the server answers its `ping` after everything
  that came before. Do not sleep.
- The permission cases are there because an instance that updates relies on its rules. A case that has to
  change is a change of the rules, and is explained in the pull request.

```bash
cargo test --locked                              # everything but veyvox-media
cargo test --locked -p veyvox --test api voice   # one file of the server
cargo test --locked -p veyvox-media              # needs a C++ compiler and Python
pnpm test:browser                                # the page in a browser against the server, see below
cargo clippy --all-targets --all-features --locked -- -D warnings
cargo fmt --all --check
```

`cargo build` leaves `veyvox-media` out, because its C++ core takes minutes. Build it with
`cargo build -p veyvox-media`.

**The page against the server.** `pnpm test:browser` runs `crates/page/tests/browser` in Chrome or Edge against
a server that it starts on an empty directory, a free port and `127.0.0.1`, and stops again. It needs
`cargo build -p veyvox` and the page in `target/page` first (`pnpm build`, or faster
`cargo run -p veyvox-page -- target/page --fast`), and for the games also their engine. `VEYVOX_BIN` names
another server program, `VEYVOX_WEB_DIR` another page, `CHROME` another browser.

- `client.test.mjs` opens a browser for each of two people: a space, an invitation, messages, a picture,
  a connection that is cut, a restart of the server, a member who is removed and a deleted space.
- `games.test.mjs` opens a game, which cannot connect to other computers by itself.
- `old-app.test.mjs` opens the page as an app from before 1.19 does, and sees that it leads to the new one.

## Clients of another version

The server and the clients of a release have the same types. The page is always that of its server, but an
installed app or a bot can be older or newer:

- Fields and events that somebody does not know are ignored on both sides, so both can be added.
- A client that cannot read the `ready` of the server says that the two do not fit. The page then loads the
  newest version of itself, and an app offers to choose another server.
- `GET /instance/info` answers `protocol` (`PROTOCOL` in `protocol/src/instance.rs`). It grows when a client
  has to do something differently, and a client that knows only a smaller number says that the two do not fit.

## Adding to it

**A route.** The action goes into a module of `services`, with its checks. The handler in
`server/src/http` parses, calls it and answers; `routes()` of that file names the path. Add a test in
`server/tests/api` and a row in [api.md](api.md).

**An event.** Add a variant to `ServerEvent` or `ClientEvent` in `protocol/src/event.rs`. Send it with
`announce`, or handle it in `server/src/ws/dispatch.rs`. What clients do with it is in
`client/src/world`. Add a row in [websocket.md](websocket.md). Old clients ignore an event they do not know,
so a new kind of thing gets a new event.

**An error code.** Add it to `protocol/src/error_codes.rs`, and give it a text in every language
([localization.md](localization.md)). Use one that exists if the client would do the same.

**A table or column.** [database.md](database.md#changing-the-schema). If it is asked for on every request,
it may belong into the facts.

`scripts/docs.test.mjs` fails when a route or an event is missing in its document.
