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
- **Web, desktop and mobile:** responsive web client, Electron desktop app, Android app and installable mobile PWA.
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

See [desktop behavior](docs/systems/desktop.md) and [signing and security limits](docs/systems/desktop-security.md).

## Mobile

**Android:** download `Veyvox-<version>-android.apk` from the same
[Releases](https://github.com/bernardokcosta/veyvox/releases) page. The
[Android app](docs/systems/mobile-native.md) opens your instance in the system
WebView on Android 9 or newer, with chat, voice and video calls and the camera;
screen sharing needs Android 10. Calls need an HTTPS instance. There is no push
service: notifications arrive while Android keeps the app running.

**iPhone and other phones:** open your instance in the browser and use
**Add to Home Screen / Install** where supported. The PWA has a touch-oriented
interface and an offline outgoing message queue. See also the
[responsive web shell](docs/systems/mobile-ui.md).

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
| `80/TCP`, `443/TCP` | the web client, with HTTPS from Caddy (all-in-one mode) |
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

The desktop app updates itself, except on macOS, and moves the settings and the sign-in of
older versions over on its own.

See [desktop compatibility](docs/systems/desktop.md) and [backup/restore](docs/systems/deployment.md)
for the full behavior and platform limitations.

## Development

Use **Node.js 22.22.2+ (22.x), 24.15.0+ (24.x), or 26+** and **pnpm 10**.
`.nvmrc`, Docker and CI select Node 24. The server needs [Rust](https://rustup.rs);
`rust-toolchain.toml` selects the version. The desktop keyboard hook needs platform-native C++ build tools;
if its rebuild cannot run, installation warns and continues for server/web work.

```bash
pnpm install --frozen-lockfile
cp .env.example .env
# Set JWT_SECRET to a secure value of at least 32 characters.
# Example generator: openssl rand -hex 32
pnpm dev
```

On PowerShell use `Copy-Item .env.example .env` instead of `cp`. Development runs
the API/WebSocket server on `3005` and Vite on `5173`. You can also use
`pnpm dev:server` and `pnpm dev:web` separately. Voice and video need a C++ compiler and
Python once: `cargo build -p veyvox-media` (Linux and macOS; on Windows use WSL).

```bash
pnpm build                 # the web client
pnpm typecheck
pnpm lint
pnpm -r test
pnpm --filter @veyvox/desktop build:ts
cargo test --locked
node scripts/check-i18n.mjs --strict --include-desktop
pnpm gen-icons
```

The strict TypeScript monorepo uses React 19/Vite/Tailwind/Zustand on the web,
Electron 45 on desktop and a server in Rust with SQLite and mediasoup; the Android
app is a small Java WebView shell. Workspace packages use `@veyvox/*`. Read [AGENTS.md](AGENTS.md) and the relevant
[subsystem specification](docs/systems/) before changing behavior. No production
deployment is implied by local development commands.

## Privacy and security

Self-hosting gives your operator control over instance data, not automatic
end-to-end encryption. This release does **not** claim E2EE: trust the
operator of the instance you connect to. Instance-side diagnostics and moderation
records have the limits described in [diagnostics](docs/systems/diagnostics.md).
Optional update checks, embeds, activity resources and integrations may contact
their respective services; do not assume all operations stay offline.
This rebrand preserves the existing desktop cookie-protection mode; it does not
introduce a new guarantee of at-rest cookie encryption.

Report vulnerabilities privately using the repository's GitHub security advisory
flow, not a public issue. See [SECURITY.md](SECURITY.md) and
[desktop security](docs/systems/desktop-security.md) for scanning/signing limits.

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

Thanks also to the contributors behind Fastify, React, Drizzle, mediasoup, Electron,
Tailwind, the bundled fonts and the wider open-source ecosystem.
