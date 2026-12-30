# Contributing to Veyvox

Thank you for helping. Bugs, ideas, translations and code are all welcome, in English or
Portuguese.

## Report a bug or propose something

Open an [issue](https://github.com/bernardokcosta/veyvox/issues). For a bug, say what you did,
what happened, what you expected, the version, and whether it is the page, the app for computers
or the one for Android. Leave out addresses of servers, names, tokens and private messages: issues
are public. Weaknesses in security go through the [private way](SECURITY.md) instead.

For anything that changes the database, the API, permissions or several parts at once, open an
issue with the problem and your approach before you write the code.

## Set up

You need [Rust](https://rustup.rs) (`rust-toolchain.toml` selects the version), Node.js 24 (or
22.22.2+ and 26+) and pnpm 10.

```bash
rustup target add wasm32-unknown-unknown   # for the page
pnpm install --frozen-lockfile
cp .env.example .env                       # then set JWT_SECRET: openssl rand -hex 32
pnpm dev                                   # builds the page, and serves it on http://localhost:3005
```

On PowerShell use `Copy-Item .env.example .env`. After a change of the page, `pnpm dev:web` builds
it again for the server that runs; `pnpm dev:server` leaves it out. Voice and video need a C++
compiler and Python once: `cargo build -p veyvox-media` (Linux and macOS; on Windows use WSL).

The app for computers is `cargo run -p veyvox-desktop`. What its calls and games need besides is in
[clients.md](docs/systems/clients.md), and the Android app in
[mobile-native.md](docs/systems/mobile-native.md).

## Before you open a pull request

Read [AGENTS.md](AGENTS.md), which has the rules of the code, and the
[specification](docs/systems/) of the part you change. Then:

```bash
cargo fmt --all --check
cargo clippy --all-targets --all-features --locked -- -D warnings
cargo test --locked
pnpm lint
pnpm check:i18n            # the texts in all languages
pnpm test:tooling
pnpm build                 # the page, into target/page
pnpm test:browser          # the page in a browser; needs cargo build -p veyvox and the page
```

- A change of behaviour comes with a test, and with its documentation in the same pull request.
- Every text that people see is in `crates/locale/texts/`, in all languages. See
  [localization](docs/systems/localization.md).
- `TERMS.md` and `TERMS.pt-BR.md` are made from those texts with `pnpm terms`.
- No new dependency without a reason, and only with a license that fits the AGPL.

By contributing you agree that your work is published under the [AGPL-3.0-only](LICENSE), and to
follow the [code of conduct](CODE_OF_CONDUCT.md).
