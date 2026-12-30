[English](README.md) · [Português (Brasil)](README.pt-BR.md)

<div align="center">
<img src="assets/brand/app-icon-1024.png" alt="Veyvox" width="144" />

# Veyvox

**Communication for your community, on infrastructure you control.**

Chat · voice · video · screen sharing · minigames

[Downloads](https://github.com/bernardokcosta/veyvox/releases) · [Documentation](docs/systems/) · [Issues](https://github.com/bernardokcosta/veyvox/issues) · [Security](SECURITY.md)

</div>

Veyvox is an independently maintained, self-hosted communication platform derived
from [Backspace](https://github.com/TheZwiss/backspace). It combines spaces and
channels, private conversations, voice and video on one selected server
with native accounts. See [package.json](package.json) for the source version;
download only builds
listed in the published releases.

## Start here

**Want to join a community?** You do not need to run a server:

1. Ask your community for its instance address, such as `https://chat.example.com`.
2. Open it in your browser, or download a desktop or Android build from [Releases](https://github.com/bernardokcosta/veyvox/releases).
3. Sign in or register according to that instance's registration policy, then use its invitations to join spaces.

**Want to host your own instance?** Follow [Installation](#installation).
**Already running this fork?** Read [Updating an existing installation](#updating-an-existing-installation) first.

## Features

- **Chat and organization:** spaces, channels, roles and permission overrides; Markdown, replies, reactions, attachments, search and unread indicators.
- **Private conversations:** friends, direct messages and group DMs; optional voice/video calls.
- **Voice, video and screen sharing:** built in, with [mediasoup](https://mediasoup.org/); quality controls, per-person/per-stream volume, push-to-talk and noise suppression. Availability depends on your server, OS, browser and hardware.
- **Minigames and soundboard:** play plugin minigames such as Juno in space voice channels and use personal sound shortcuts.
- **25 interface languages:** automatic system-language selection or an explicit choice, including Brazilian Portuguese and Arabic RTL.
- **Computer, phone and browser:** native apps in Rust for Windows, macOS, Linux and Android, and a page for the browser that can be installed on phones.
- **Operator tools:** registration/moderation controls, SQLite snapshots, backup/restore tooling and source-version information.

## Desktop app

Use [Releases](https://github.com/bernardokcosta/veyvox/releases) to select a **published** build for your machine:

| Platform | Installer patterns (`<version>` is the published release version) | Notes |
| --- | --- | --- |
| Windows | `Veyvox-<version>-win-x64.exe` / `-win-arm64.exe` | Choose your architecture; x64 is the fallback when unsure. Installers are not Authenticode-signed. |
| Linux | `Veyvox-<version>-linux-x86_64.AppImage` / `-linux-arm64.AppImage`; `-linux-amd64.deb` / `-linux-arm64.deb`; `-linux-x86_64.rpm` / `-linux-aarch64.rpm` | AppImage, Debian or RPM package; for glibc 2.35 or later (Ubuntu 22.04, Debian 12, Fedora 36). The packages are not signed. |
| macOS | `Veyvox-<version>-mac-arm64.dmg` / `-mac-x64.dmg` | Apple Silicon or Intel, macOS 12.3 or later. Ad-hoc signed, not notarized; updates require a manual download. |

The app asks for your instance address. No central Veyvox account or public
default server is required. The files `latest*.yml` and `veyvox-update.json` are for
updates and are not installers. Historical releases retain their original filenames.

See [how the app is built and packaged](docs/systems/clients.md#packages) and [what protects its updates](docs/systems/clients.md#new-versions-of-the-app).

## Mobile

**Android:** download `Veyvox-<version>-android.apk` from the same
[Releases](https://github.com/bernardokcosta/veyvox/releases) page. The
[Android app](docs/systems/mobile-native.md) is native, for Android 9 or newer,
with chat, voice and video calls, the camera, games and sharing from other apps;
screen sharing needs Android 10. Notifications while the app is closed need an app
that delivers them by [UnifiedPush](https://unifiedpush.org/), such as ntfy.

**iPhone and other phones:** open your instance in the browser and use
**Add to Home Screen / Install** where supported. On a phone the page has the same
layout as the Android app, and keeps messages that you write without a connection until
it is back. See also the [layout for phones](docs/systems/mobile-ui.md).

## Installation

### New self-hosted instance

You need a Linux machine (amd64 or arm64) with Docker and a domain that leads to it.
Docker Engine 24+ is recommended. The installer offers all-in-one, existing
reverse-proxy and tunnel modes:

```bash
git clone https://github.com/bernardokcosta/veyvox.git
cd veyvox
./install.sh
```

The installer guides you through configuration, creates secrets and starts the
stack. Protect the first registration: **the first registered account becomes the
instance administrator**. There is no default login/password.

Open these ports in the firewall of your provider and forward them on your router:

| Port | For |
| --- | --- |
| `80/TCP`, `443/TCP` | the page and the API, with HTTPS from Caddy (all-in-one mode) |
| `50000/UDP`, `50000/TCP` | voice, video and screen sharing |
| `7777/UDP` | real-time games |
| `7778/UDP` | optional: only for games that connect players directly |

Clients connect to the last three rows directly. **They do not go through a tunnel, a
reverse proxy or Cloudflare**: if your domain leads to one of those, set
`MEDIA_PUBLIC_HOST` and `GAME_PUBLIC_HOST` in `.env` to an address that reaches the
machine. Without one, everything but voice, video and real-time games works. A reverse
proxy of your own has to pass WebSocket traffic on.

Everything runs in one container, with `ghcr.io/bernardokcosta/veyvox` as its image. The
server inside listens on `3000`, for the proxy only. See
[deployment and configuration](docs/systems/deployment.md) and [`.env.example`](.env.example)
for the rest.

### Updating an existing installation

In the directory of the instance:

```bash
./update.sh --check
./update.sh
```

It copies the database, gets the newest version, restarts the server and puts the
version from before back if the new one is not well. Copy `data/` and `.env` to another
machine now and then: the copies of the database do not have the uploads in them.

**From 1.18:** the same command moves the instance to the new server. Accounts, messages,
files and sign-ins stay, your old database is kept unchanged, and your own proxy may go on
using the name `backspace`. Open the ports above afterwards. What happens in detail, what to
do when it stops, and how to go back is in
[From 1.x](docs/systems/deployment.md#4-from-1x). Instances older than 1.18.3 go to 1.18.7
first.

Do **not** clone into a new directory, use `--remove-orphans`, or start a second stack
with the same data.

The app for Windows and the AppImage update themselves. The `.deb`, the `.rpm` and the app for
macOS say that there is a new version, and you install it. The app takes over the settings and
the sign-in of older versions.

See [new versions of the app](docs/systems/clients.md#new-versions-of-the-app) and
[backup/restore](docs/systems/deployment.md#5-backups) for the details.

## Development

The server, the page and the apps need [Rust](https://rustup.rs); `rust-toolchain.toml` selects the
version. The scripts need **Node.js 22.22.2+ (22.x), 24.15.0+ (24.x), or 26+** and **pnpm 10**;
`.nvmrc` and CI select Node 24.

```bash
rustup target add wasm32-unknown-unknown   # for the page
pnpm install --frozen-lockfile
cp .env.example .env
# Set JWT_SECRET to a secure value of at least 32 characters.
# Example generator: openssl rand -hex 32
pnpm dev
```

On PowerShell use `Copy-Item .env.example .env` instead of `cp`. `pnpm dev`
builds the page and runs the server on `http://localhost:3005`, which delivers it. After a change
of the page, `pnpm dev:web` builds it again for the server that runs; `pnpm dev:server` leaves it
out. Voice and video need a C++ compiler and Python once: `cargo build -p veyvox-media` (Linux
and macOS; on Windows use WSL).

The app for computers is `cargo run -p veyvox-desktop`. What its calls and games need besides is
in [clients.md](docs/systems/clients.md), and the Android app in
[mobile-native.md](docs/systems/mobile-native.md).

```bash
pnpm build                 # the page, into target/page
cargo test --locked
cargo clippy --all-targets --all-features --locked -- -D warnings
pnpm lint
pnpm check:i18n            # the texts in all languages
pnpm test:tooling
pnpm test:browser          # the page in a browser; needs cargo build -p veyvox and the page
pnpm gen-icons
```

Everything is one Rust workspace in `crates/`: the server with SQLite and mediasoup, and the
clients, whose screens are written once with [Dioxus](https://dioxuslabs.com) for computers, phones
and the browser, where they run as WebAssembly. Read [AGENTS.md](AGENTS.md) and the relevant
[subsystem specification](docs/systems/) before changing behavior. No production
deployment is implied by local development commands.

## Privacy and security

Self-hosting gives your operator control over instance data, not automatic
end-to-end encryption. This release does **not** claim E2EE: trust the
operator of the instance you connect to. Instance-side diagnostics and moderation
records have the limits described in [diagnostics](docs/systems/diagnostics.md).
Optional update checks, embeds, activity resources and integrations may contact
their respective services; do not assume all operations stay offline.
The app for computers keeps your session in the keychain of the system, the Android app
encrypts it with a key that stays on the phone, and a browser has it in the storage of
the page.

Report vulnerabilities privately using the repository's GitHub security advisory
flow, not a public issue. See [SECURITY.md](SECURITY.md) and the
[packages of the app](docs/systems/clients.md#packages) for scanning/signing limits.

## Origin, credits and license

Veyvox is an **independently maintained community fork** of
[the original Backspace](https://github.com/TheZwiss/backspace), created by
**Jannis Braun (TheZwiss)**. Thank you to Jannis and **all contributors to the
original project** for the foundation that made this work possible.

Veyvox's maintenance, fork changes and new visual identity are independent. This
is not an official upstream rename, an upstream release or a statement of
endorsement/affiliation. The Veyvox artwork was supplied by this fork's maintainer,
not attributed to the original creator.

The code is distributed under **[GNU AGPL-3.0-only](LICENSE)**. Preserve original
copyright and license notices; bundled third-party components keep their own
licenses, recorded in [NOTICE](NOTICE). If you operate a modified network service,
offer its complete corresponding source; `VEYVOX_SOURCE_URL` must identify the
source you actually run. Upstream's separate commercial terms do not grant a
commercial license for this independent fork or rights to upstream trademarks.

Thanks also to the contributors behind Dioxus, Blitz, Skia, mediasoup, WebRTC, LiveKit, the
Chromium Embedded Framework, Tailwind, the bundled fonts and the wider open-source ecosystem.
