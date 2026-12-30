# AGENTS.md — Veyvox

Self-hosted Discord alternative (AGPL-3.0-only, independently maintained fork). Server and clients are Rust (`crates/`): apps for Windows, macOS, Linux and Android, and a page for browsers in WebAssembly. `rust-toolchain.toml` has the compiler. Node (`.nvmrc`) and pnpm 10 are only for the tooling in `scripts/`.

Read `docs/systems/server.md` for how the server is built and `docs/systems/clients.md` for the clients; why is in `docs/decisions/0004-rust-server.md` and `0006-native-clients.md`.

## Commands

```bash
pnpm install
cp .env.example .env          # then set JWT_SECRET (openssl rand -hex 32, min 32 chars)
pnpm dev                      # builds the page (--fast) and runs the server with it on :3005 (dev ignores PORT; prod uses 3000)
pnpm dev:server               # the server only
pnpm dev:web                  # builds the page only; a running server delivers it
cargo run -p veyvox-desktop   # the app

cargo fmt --all --check
cargo clippy --all-targets --all-features --locked -- -D warnings
cargo test --locked                          # one test: cargo test -p veyvox --test api <name>
cargo clippy -p veyvox-web -p veyvox-worklet --target wasm32-unknown-unknown --locked -- -D warnings
bash scripts/check-apps.sh                   # the apps for computers with the engines of calls and pages; downloads WebRTC and Chromium
cargo build -p veyvox-media                  # voice and video on the server; needs C++ and Python, not on Windows (use WSL)
cargo build -p veyvox-game-js --profile game-engine --target wasm32-wasip1   # runs games written in JavaScript

pnpm build                    # the page as in a release, into target/page
pnpm style                    # writes crates/ui/assets/style.css; after a new Tailwind class or a change in crates/ui/styles
pnpm emoji                    # writes the emoji of the clients
pnpm check:i18n               # keys, placeholders and plurals of all languages
pnpm lint                     # eslint for the JavaScript that is left, --max-warnings 0
pnpm test:tooling             # scripts, installer, workflows, documents, benchmarks
pnpm test:browser             # the page in a real browser against target/debug/veyvox
node benchmarks/bench.mjs     # what it can carry: benchmarks/README.md
bash scripts/package-app.sh packages   # the packages of the app for this computer
```

CI (`ci.yml`): lint, tooling, Rust, the page with its browser tests, and, when their files changed, voice and video, the container image, the apps on Windows, macOS and Linux (`native-apps.yml`) and Android (`mobile-android.yml`). `Build & test` is the required check; `security.yml` and CodeQL are separate required ones. See `docs/systems/security-scanning.md`.

## Gotchas (read before touching code)

- **Any user-facing string goes through the catalogs** in `crates/locale/texts/` (`docs/systems/localization.md`); server errors use the `ErrorCode` wire contract. `pnpm check:i18n` fails otherwise.
- **`crates/ui/assets/style.css` is generated** and committed. A class that nothing used before has no rule until `pnpm style` ran.
- **`vendor/` has changed copies** of Blitz, its painter and libwebrtc. `vendor/README.md` says what is different; keep it true.
- **`pnpm-workspace.yaml` has to stay**, although there are no packages: without it pnpm goes up from a git worktree and installs in the checkout around it.
- **Dockerfile copies paths one by one.** A build script that reads a new top-level path passes all tests and still breaks the image. Add the `COPY` line; CI's `image` job catches misses.
- **Blitz is not a browser.** No `<select>`, range input or media element, and some CSS is missing. Look at a change of the interface in the app and in a browser.
- **`data/` (veyvox.db + uploads/ + backups/ + games/ + diagnostics/) is runtime state**, mounted at `/app/data` in the container. Never commit it, never delete it to "reset" someone else's instance.
- **Migrations run at boot, after a copy of the database.** Add a numbered file in `crates/store/src/schema/`; never change one that was released. See `docs/systems/database.md`.

## Layout

```
Shared
crates/domain/    — the rules (permissions, ids) as pure Rust; no I/O
crates/protocol/  — everything that goes over the wire
crates/images/    — reading pictures nobody can trust
crates/film/      — what is in a film, and writing one

Server
crates/store/     — SQLite: schema, migrations, backups, conversion from 1.x
crates/services/  — what the server does: checks, writes, tells people
crates/server/    — the program `veyvox`: HTTP, WebSocket, settings; tests/api drives it from outside
crates/media/     — the program `veyvox-media`: calls, on mediasoup
crates/play/      — the program `veyvox-play`: real-time games, on QUIC
crates/link/      — how the server talks to those two
crates/plugins/, crates/game-js/ — the sandbox for games, and the engine for those in JavaScript

Clients (docs/systems/clients.md has all of them)
crates/client/    — connection, API, and what the server said (`World`)
crates/call/      — the rules of a call on the side of a client
crates/ui/        — every screen, in Dioxus; assets/ and styles/ too
crates/locale/    — texts/ in 25 languages
crates/desktop/, crates/native/, crates/platform/ — the app for computers
crates/android/, crates/java/ — the app for Android
crates/web/, crates/page/, crates/worklet/ — the page for browsers, and what builds it
crates/call-host/, crates/rtc/, crates/audio/, crates/video/, crates/voice/ — devices, codecs and connections of calls
crates/embed/, crates/pages/, crates/game-link/ — games and players of other sites
crates/activity/, crates/old-app/, crates/update/, crates/package/ — running games, taking over, updates, packages

vendor/           — changed copies of others' crates
examples/bots/    — bots that show the API
benchmarks/       — chat, database, calls, failures of calls, games; in no release
scripts/          — Node tooling and the parts of install.sh/update.sh
```

## How to work

- **Read before writing.** Look at the code, the spec and the tests of what you change, and follow the patterns there. When code and docs disagree, the code is what happens: fix the doc in the same change.
- **Do what was asked.** No refactors, optimizations or restyling nobody asked for; mention them instead.
- **Ask only when the answer changes the result** and neither the code nor the docs have it. Do not interrupt a clear task.
- **Use subagents** for broad research, independent parts or a second look at a risky change, not for small linear work. Check what they return.
- **Finish with facts**: what changed, which checks ran and their result, what was not checked.
- **This file is an index.** Rules of a subsystem live in its spec. Update this file when commands, layout, stack or workflow change, and leave out details that go stale.

## Quality

- **Every behaviour change comes with tests**: the normal case, the limits and the refusals. A bug fix starts with a test that fails. Name a test after the behaviour, one behaviour each, and test through the public interface.
- **Simple first.** An abstraction needs a second real use. Small functions and modules with one job; no clever code where plain code reads better.
- **Name domain values** (limits, states, codes, bits) as constants or enums, in one place. A literal that is obvious where it stands needs no name.
- **Comments say why**; names and types say what. Public Rust items have `///` docs, with `# Errors` where they can fail.
- **Braces on every control structure** and a blank line between logical steps, in new and changed code. Do not reformat old code for it.
- **Performance is measured.** State the number, how it was taken and its limits. Use async for waiting, never for computing or blocking calls; bound every queue and cache.
- **Text files are UTF-8 without BOM.**

## Rust

Read the skill `rust-best-practices` before writing Rust (`skills-lock.json` says where it is from; `.agents/` is not in git). Beyond it, here:

- **The server's architecture comes first.** Clients, games and tooling adapt to it; do not bend the server to keep one of them unchanged. What has to survive is people's data, sign-ins, bots and webhooks.
- **Dependencies point inwards**: transport → services → `domain`, and on the clients desktop, Android or page → `ui` → `client`, `call` → `domain`. `domain` reads no database, socket or clock.
- **Make wrong states impossible to write**: a type per id (`UserId`, not `u64`), enums instead of flags, text parsed once at the edge.
- **No panics outside tests.** Libraries return `thiserror` types; `anyhow` only in a binary's `main`. `unsafe` is forbidden but in the few crates that talk to a system, a graphics card or libwebrtc, with a reason at each block.
- **Silence a lint with `#[expect(…, reason = "…")]`**, never `#[allow]`.
- **`client`, `call` and `ui` also run in browsers.** Nothing there may wait for a thread, read a file or ask the system: that is what `Host`, `Engine` and `Films` are for.

## This repository is public

Never commit, in code, tests, docs, plans, screenshots or commit messages: names, e-mails, usernames, IP addresses or hostnames of real people and instances, paths of somebody's computer, session links, keys, tokens, or how a real instance is deployed. Use `example.com`, `192.0.2.1`, `alice`. Deleting a file does not remove it from the history. Working notes, plans and test evidence go in `.superpowers/`, which git ignores.

## Rules

- **One selected server, native IDs.** Use the authenticated native account ID for comparisons, permissions and calls, and the existing primary API/socket. Current-server metadata scopes caches/transfers/drafts, never alternate credentials. Preserve exact legacy usernames; do not infer identity from `@`. See `auth.md`.
- **Complete implementations only** — no placeholders, TODO stubs, or partial components. Match surrounding patterns; don't introduce new ones.
- **No new dependencies without justification.** Must be permissive (MIT/ISC/Apache-2.0/BSD) or weak-copyleft only at arm's length. Never strong copyleft (GPL/AGPL) or SSPL/BUSL/non-commercial — incompatible with `AGPL-3.0-only`.
- **Architectural changes need a design note first** (a short issue laying out problem, approach, and alternatives): new global mechanisms, framework deps/platforms, DB schema, REST/WS contracts, permission model, or anything spanning >2 subsystems.
- **Update `docs/systems/*.md` in the same PR when you change** schema, API routes, WS events, permissions, voice, design system, or localization. Never for plain UI/logic fixes.
- **Design system "Aether Drift"** (`docs/systems/design-system.md`): floating elements use glass (`.glass*`), never `bg-surface-elevated`; form inputs use `.input-standard` / `.input-search` / `.input-embedded` / `.input-danger` (no resting borders); brand primary `#7c6cf6`.
- **PR-ready means**: what you changed builds and starts clean + affected tests pass + `pnpm lint` and `cargo clippy` exit 0 + spec updated + you ran the thing (screenshot/recording for packaging or UI changes).

## Subsystem specs

One file per subsystem under `docs/systems/` — **read the one you touch before changing it**: `server`, `database`, `api`, `websocket`, `permissions`, `voice`, `auth`, `bots`, `webhooks`, `dm-system`, `push`, `spaces`, `social`, `sounds`, `soundboard`, `games-platform`, `activity-presence`, `clients`, `admin`, `uploads`, `embeds`, `search`, `desktop`, `desktop-security`, `mobile-ui`, `mobile-native`, `message-list`, `design-system`, `localization`, `diagnostics`, `deployment`, `security-scanning`, `web-security`, `clients` (all `.md`).
