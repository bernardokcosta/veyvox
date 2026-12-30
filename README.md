**English** · [Português (Brasil)](README.pt-BR.md)

<div align="center">

<img src="assets/brand/app-icon-1024.png" alt="" width="128" />

# Veyvox

**Your group's place to talk, play and hang out, on your own server.**

Chat, voice, video, screen sharing and games. Free, open source and self-hosted.

[![Release](https://img.shields.io/github/v/release/bernardokcosta/veyvox?include_prereleases&label=release&color=7c6cf6)](https://github.com/bernardokcosta/veyvox/releases)
[![CI](https://img.shields.io/github/actions/workflow/status/bernardokcosta/veyvox/ci.yml?branch=master&label=checks)](https://github.com/bernardokcosta/veyvox/actions/workflows/ci.yml)
[![License](https://img.shields.io/badge/license-AGPL--3.0-7c6cf6)](LICENSE)

[**Download**](https://github.com/bernardokcosta/veyvox/releases) · [**Host your own**](#host-your-own) · [Documentation](docs/systems/) · [Compare](docs/comparison.md)

<img src="assets/readme/veyvox.png" alt="A space in Veyvox with its channels, a conversation and the list of members" width="900" />

</div>

## What it is

Veyvox is a complete communication platform that you run yourself. There is no company in
the middle: the accounts, messages and files are on your server, and you decide who may
join and which rules apply. There is no advertising, no tracking and no paid plan.

## What you get

| | |
| --- | --- |
| **Chat** | Spaces, channels, roles and permissions. Replies, reactions, files, stickers, GIFs, pins, bookmarks and search. |
| **Private** | Friends, direct messages and groups, with calls. |
| **Voice and video** | Voice channels with noise suppression, push-to-talk and a volume for each person. |
| **Screen sharing** | Up to 4K and 120 frames per second, as far as you allow it and the hardware can. |
| **Games and sounds** | Games to play together in a call, and a soundboard for every space. |
| **Bots and webhooks** | An open API with slash commands, and [examples](examples/bots) to start from. |
| **For whoever runs it** | Invites, moderation, limits, automatic backups, terms of your own, and updates with one command. |
| **For everybody** | 25 languages, light and dark, and one interface on every device. |

## Get the app

You only need the address of your group's server, such as `https://chat.example.com`. You
can also just open it in the browser.

| System | File in [Releases](https://github.com/bernardokcosta/veyvox/releases) | Needs |
| --- | --- | --- |
| **Windows** | `win-x64.exe`, `win-arm64.exe` | Windows 10 or later |
| **macOS** | `mac-arm64.dmg` (Apple), `mac-x64.dmg` (Intel) | macOS 12.3 or later |
| **Linux** | `.AppImage`, `.deb` or `.rpm`, for x64 and arm64 | glibc 2.35 or later |
| **Android** | `android.apk` | Android 9 or later |
| **iPhone and others** | the address in the browser, then *Add to Home Screen* | |

The apps are native, without Electron. They are not signed with a paid certificate, so
Windows and macOS may warn you the first time. Those for Windows and the AppImage update
themselves; the others tell you when there is a new version. Notifications of the Android
app while it is closed need a [UnifiedPush](https://unifiedpush.org/) app such as ntfy.

> [!NOTE]
> These apps begin with version 1.19, which is still a beta. The latest stable version is 1.18.

## Host your own

You need a Linux machine (x64 or arm64, a Raspberry Pi is enough for a small group) with
Docker, and a domain that leads to it:

```bash
git clone https://github.com/bernardokcosta/veyvox.git
cd veyvox
./install.sh
```

The installer asks a few questions, creates the keys, gets a certificate and starts
everything. **The first account that is created administers the server**, so create yours
right away.

Open these ports in the firewall and on your router:

| Port | For |
| --- | --- |
| `80/TCP`, `443/TCP` | the page and the API |
| `50000/UDP`, `50000/TCP` | voice, video and screen sharing |
| `7777/UDP` | real-time games |
| `7778/UDP` | only for games that connect players directly |

Voice, video and games do not go through a tunnel, a reverse proxy or Cloudflare. If your
domain leads to one of those, set `MEDIA_PUBLIC_HOST` and `GAME_PUBLIC_HOST` in `.env` to an
address that reaches the machine. Everything else is in
[deployment](docs/systems/deployment.md) and [`.env.example`](.env.example).

### Update

```bash
./update.sh --check
./update.sh
```

It copies the database first, and puts the version from before back if the new one is not
well. Now and then, copy `data/` and `.env` to another machine too: the copies of the
database do not have the uploads in them.

**From 1.18**, the same command moves the server to the new one and keeps accounts,
messages, files and sign-ins. Read [From 1.x](docs/systems/deployment.md#4-from-1x) before.
Do not clone into a new directory, use `--remove-orphans`, or start a second stack on the
same data.

## Privacy and security

- **Nothing goes to us.** The project has no accounts, no telemetry and no central server.
- **The operator can read messages.** Connections are encrypted, but there is no end-to-end
  encryption. Use servers of people you trust.
- **Some functions contact others**, such as GitHub for updates or YouTube for videos. The
  [privacy policy](TERMS.md#privacy-policy) lists them.
- **Found a hole?** Report it privately, as [SECURITY.md](SECURITY.md) explains.

## Terms

Veyvox is for adults (18+), and for having a good time together. It must not be used for
crimes, abuse or harassment, and the project does not support any of that. Whoever runs a
server is responsible for it, and can add terms of their own. Everybody accepts the
[Terms of Use and Privacy Policy](TERMS.md) before they sign in.

## How it is made

One Rust workspace in [`crates/`](crates): the server with SQLite and
[mediasoup](https://mediasoup.org/), and the clients, whose interface is written once with
[Dioxus](https://dioxuslabs.com) for computers, Android and the browser. With
[Rust](https://rustup.rs), Node.js 24 and pnpm 10:

```bash
rustup target add wasm32-unknown-unknown
pnpm install --frozen-lockfile
cp .env.example .env    # then set JWT_SECRET, for example with: openssl rand -hex 32
pnpm dev                # http://localhost:3005
```

[CONTRIBUTING.md](CONTRIBUTING.md) has the rest: the app for computers, the checks and how to
propose a change. [`docs/systems/`](docs/systems/) describes every part, and
[`benchmarks/`](benchmarks) measures what a server can carry.

## Help

Questions, ideas and bugs go into the [issues](https://github.com/bernardokcosta/veyvox/issues).
Please follow the [code of conduct](CODE_OF_CONDUCT.md). For an account or for content on a
server, ask whoever runs that server: we have no access to it.

## License and credits

Veyvox is free software under the [GNU AGPL-3.0-only](LICENSE). If you change it and offer it
to others over a network, offer them your source code too; `VEYVOX_SOURCE_URL` says where it is.
Components of others keep their own licenses, listed in [NOTICE](NOTICE).

<sub>Veyvox is maintained independently. It is derived from
[Backspace](https://github.com/TheZwiss/backspace) by Jannis Braun (TheZwiss) and its
contributors, whom we thank for the foundation, and is neither affiliated with nor endorsed by
that project. Thanks also to those behind Dioxus, Blitz, Skia, mediasoup, WebRTC, LiveKit, the
Chromium Embedded Framework, Tailwind and the bundled fonts.</sub>
