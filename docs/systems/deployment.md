# Deployment & Operations

How Veyvox is installed, updated, backed up and published.

| File | What it is |
|---|---|
| `Dockerfile`, `docker-entrypoint.sh` | The image: the server, its helper programs and the web client |
| `docker-compose.yml` | The `veyvox` service, and `caddy` for HTTPS |
| `docker-compose.proxy.yml` | On top of it, for your own reverse proxy or a tunnel |
| `Caddyfile` | Caddy's configuration, only used in all-in-one mode |
| `install.sh`, `update.sh`, `backup.sh`, `restore.sh` | What an operator runs |
| `scripts/ops/` | What those four share, and the way from 1.x |
| `.github/workflows/docker-publish.yml` | Publishes the image for amd64 and arm64 |
| `.github/workflows/ci.yml`, job `image` | Builds, runs and scans the image for every pull request |
| `scripts/check-image.sh` | Runs an image as an instance does: a new one, and one of 1.18.7 that moves |

## 1. Overview

One container runs one program, `veyvox`. It serves the API, the WebSocket and the web
client on port 3000, and starts two helper programs beside itself: `veyvox-media` for
voice and video and `veyvox-play` for real-time games. If one of them ends it is started
again. There is no Node, no LiveKit and no other service.

### Ports

| Port | For | Setting | Who connects |
|---|---|---|---|
| 80, 443 TCP | the web client and the API, through Caddy | | everybody (all-in-one mode) |
| 50000 UDP and TCP | voice, video, screen share | `MEDIA_PORT` | everybody in a call |
| 7777 UDP | real-time games | `GAME_PORT` | everybody in such a game |
| 7778 UDP, optional | tells players their own address | `GAME_STUN_PORT` | players of games that connect them directly |
| 3000 TCP | the server itself | `PORT` | Caddy or your proxy only, never published |

Open them in the firewall of your provider and forward them on your router. Docker opens
the firewall of the machine itself, past ufw and firewalld. TCP on 50000 is for networks
that let no UDP through. Port 7778 matters only for games that an administrator allowed to
connect players directly; closed, everything else works.

**These ports do not go through a tunnel, an HTTP proxy or Cloudflare.** Clients connect to
them directly, at `MEDIA_PUBLIC_HOST` and `GAME_PUBLIC_HOST`. Without these settings that is
`DOMAIN` without its port, which is right where the domain leads to this machine. Where it
leads to a tunnel or Cloudflare, set both to an address that reaches the machine: an IP
address, or a DNS name that Cloudflare does not proxy. People in calls can see it. If there
is none, everything but voice, video and real-time games works.

A port has to be the same inside and outside the container, because the server tells clients
the one it knows. Compose takes both from the same setting.

**More than one processor for calls.** `MEDIA_WORKERS` is 1 in Compose. Each worker uses one
core and a port of its own, counted up from `MEDIA_PORT`. For four, set `MEDIA_WORKERS=4` and
`MEDIA_PORT_LAST=50003`, and open all of them. With more than one, a call whose worker fails goes
on with another at once; with one it waits about a second for the new one.

**Large calls (optional).** Linux gives a UDP socket a small buffer. If voice breaks up while
the machine is busy, allow a larger one and restart the server:

```bash
printf 'net.core.rmem_max=4194304\nnet.core.wmem_max=4194304\n' | sudo tee /etc/sysctl.d/60-veyvox.conf
sudo sysctl --system
```

### Deployment modes

`install.sh` writes the mode to `.env` as `DEPLOY_MODE`.

| Mode | Who does HTTPS | The server listens on |
|---|---|---|
| `allinone` (default) | the Caddy that comes with it, on ports 80 and 443 | the Docker network only |
| `proxy` | your reverse proxy | `127.0.0.1:APP_PORT` |
| `tunnel` | your tunnel (Cloudflare, Tailscale) | `127.0.0.1:APP_PORT` |

In `proxy` and `tunnel` mode `.env` has `COMPOSE_FILE=docker-compose.yml:docker-compose.proxy.yml`.
Compose reads it, so every `docker compose` command in the directory uses both files. The
second one publishes the server on loopback and leaves Caddy out.

**The old name.** On its Docker network the server also answers to `backspace`, its name until
1.18, so a proxy or a Caddyfile that says `backspace:3000` goes on working. New ones should
say `veyvox:3000`.

**Server proxy-awareness.** The server uses `TRUSTED_PROXY_HOPS` (default 1) to bound how far it reads `X-Forwarded-*`. Set `TRUSTED_PROXY_ADDRESSES` to a comma-separated list of proxy IPs or CIDRs as seen from the application to require an address match at every trusted hop. For example, a single loopback proxy can use `TRUSTED_PROXY_ADDRESSES=127.0.0.1,::1`. Without the list only the count decides. Direct access should use `TRUSTED_PROXY_HOPS=0`. `getPublicOrigin()` uses `https://${DOMAIN}` whenever `DOMAIN` is set and `PUBLIC_ORIGIN` is unset.

**Trusted hop count (`TRUSTED_PROXY_HOPS`).** Configure the actual trusted reverse-proxy count in `.env`, default **1**, rather than trusting every forwarded address. The server refuses non-integers, negatives and values above 4 at boot; blank uses the default (web-security.md §9). `install.sh` preserves an explicit value and comments the generated default. Compose passes `.env` via `env_file`. The count controls `request.ip`, request logging and IP-keyed rate limits; set it accurately for the deployment rather than accepting a client's leftmost forwarded address. Native account-keyed budgets remain separate (api.md).

One is correct for all three modes as shipped: the bundled Caddy, an operator's reverse proxy and a tunnel daemon are each one hop. Two deployments need a different number, and the app cannot detect either of them for itself:

- **A CDN in front of your own reverse proxy** is two hops. Left at 1, the app sees the CDN's address and everyone behind it shares a rate-limit bucket. Set `TRUSTED_PROXY_HOPS=2` **if your inner proxy appends to `X-Forwarded-For`**, which nginx configured with the snippet above does. If the inner proxy is the bundled Caddy, the number on its own does nothing: Caddy discards the CDN's entry unless its `trusted_proxies` names the CDN, so the app is handed the CDN's address whatever the count. Configure `trusted_proxies` in the Caddyfile first, then set 2. See [web-security.md](web-security.md) section 9.
- **No proxy at all**, the app exposed directly on its port, is zero hops. Left at 1, the app believes an `X-Forwarded-For` header a client sends, because from inside the process one proxy and one lying client look the same. Set `TRUSTED_PROXY_HOPS=0`, which ignores the header and uses the socket address.

Too low costs a shared bucket; too high hands the key back to the client. **Your proxy config needs no change for this:** appending to `X-Forwarded-For` (nginx's `$proxy_add_x_forwarded_for`, which the snippet this installer prints uses) is exactly what the hop count expects, and Caddy's overwrite is fine too. An evaded rate limit was never an authentication bypass, since every route still authenticates and authorizes; what it cost was the brake on brute force and flooding. See [web-security.md](web-security.md) section 9.

**Custom Cloudflare Tunnel → Nginx → app.** This is not the shipped single-proxy
topology: Nginx normally sees the local tunnel's `127.0.0.1`, and appending that
address with the default one-hop app policy incorrectly puts all visitors into
one HTTP bucket. When Nginx listens **only on loopback** for the local cloudflared
connector, it can normalize Cloudflare's visitor address before forwarding:

```nginx
listen 127.0.0.1:8090;
set_real_ip_from 127.0.0.1;
real_ip_header CF-Connecting-IP;
real_ip_recursive off;
# In the application's proxy location:
proxy_set_header X-Real-IP $remote_addr;
proxy_set_header X-Forwarded-For $remote_addr;
```

Keep the app's `TRUSTED_PROXY_HOPS=1` in this normalized topology. Never copy the
loopback trust rule to a public listener or trust arbitrary incoming client IP
headers. Cloudflare must supply CF-Connecting-IP through the trusted tunnel;
missing/invalid values fail closed to the connector's shared bucket. Validate
with `nginx -t`, use a graceful reload rather than restarting voice/application
containers, and check that two different visitor addresses have independent
remaining budgets while changing a visitor-supplied XFF does not change one.
Keep a private configuration backup for rollback. This incident correction does
not disable rate limits or change credentials, user data or the application image.

**Custom public port.** Put a public port other than 443 in `DOMAIN` (`chat.example.com:1443`).
Links that leave the server use `https://DOMAIN`, or `PUBLIC_ORIGIN` if it is set. Only `proxy`
mode can have one: `allinone` needs 80 and 443 for certificates, and a tunnel uses 443. Pass
`Host` unchanged (`$http_host` in nginx, not `$host`, which drops the port).

### Image

`ghcr.io/bernardokcosta/veyvox`, for `linux/amd64` and `linux/arm64`. The `Dockerfile` has four
stages:

1. **`web`** builds the web client with Node and pnpm. A change in the server does not touch it.
2. **`manifests`** leaves of the Rust workspace what decides about its dependencies: the
   `Cargo.toml` files, `Cargo.lock` and empty programs. Docker compares its result by content.
3. **`server`** compiles the dependencies from that, mediasoup's C++ among them, and then our
   code. A change in our code reuses the first part.
4. **`runtime`** is Debian with `ffmpeg` (pictures of videos, sounds) and `ca-certificates`,
   the three programs and the web client. No compiler, no Node, no source.

Every base is pinned by the digest of its multi-arch index. To renew one, ask for the digest
of the tag (`docker buildx imagetools inspect debian:trixie-slim`) and change the line. The tag
of the `rust` image has to be the version in `rust-toolchain.toml`; a test holds them together.

The release profile in `Cargo.toml` was measured on an 8-thread x86-64 machine:

| | `veyvox` | `veyvox-play` | `veyvox-media` | Build of the first two |
|---|---|---|---|---|
| thin LTO, 4 units, with symbols | 31.4 MB | 18.7 MB | 17.9 MB | 228 s |
| **thin LTO, 4 units, stripped** | 23.3 MB | 14.1 MB | 14.5 MB | 228 s |
| full LTO, 1 unit, debug information stripped | 24.1 MB | 15.7 MB | | 546 s |

mediasoup took 341 s more, once.

**Nothing in the container can be changed but `./data`.** Compose starts it with a read-only
root filesystem, a small `/tmp` in memory, `no-new-privileges` and no capabilities but the four
that `docker-entrypoint.sh` needs: `CHOWN` and `DAC_OVERRIDE` to give files in `./data` to uid
1000, `SETUID` and `SETGID` to become that user. After that the server has none. Only files that
are not uid 1000's yet are changed, so a start is quick after the first one. Do not add
`init: true`: the server handles its signals itself, and an init without the capability to
send them to another user could not stop it.

The health check is `veyvox health`, which asks the server on its own port.

**AGPL § 13.** `VEYVOX_COMMIT` is a build argument that ends up in the image, and
`GET /api/instance/info` tells which commit runs. `install.sh`, `update.sh` and the workflow set
it. If you run a changed version, set `VEYVOX_SOURCE_URL` to your source.

### Publishing

`docker-publish.yml` runs for every `v*` tag. Each architecture is built on a machine of its own
kind, scanned by Trivy (a fixable HIGH or CRITICAL finding ends it) and pushed without a name.
Only when both are there does the last job give them the tags `{version}`, `{major}.{minor}`,
`sha-<commit>` and, for a version without a hyphen, `latest`. The image has an SBOM and a
provenance attestation; Docker Engine 24 or newer is recommended because of them.

- **A new package is private.** After the first push, make `veyvox` public once in the package
  settings on GitHub, and only then announce the version. Until it is public `./update.sh` cannot
  pull it, says so and leaves the instance as it is.
- **The images of 1.x are gone**, with their name `ghcr.io/bernardokcosta/backspace`. Docker
  Compose builds 1.18 from the source of its tag, which needs no compiler. Never publish this
  image under that name. An installation that pulls it with its old `docker-compose.yml` would
  start a server without the ports for voice, with a health check that needs Node, and go back
  after it converted the database.

### Web bundle and the precache limit

The frontend's service worker (vite-plugin-pwa, `generateSW`) precaches the whole build so the app starts offline. Workbox leaves any file larger than `maximumFileSizeToCacheInBytes` out of the precache manifest with only a build warning, so a main chunk that outgrows the limit silently stops being cached. The limit is defined once, as `PRECACHE_MAX_FILE_BYTES` in `packages/web/src/build/precache.ts`, next to `PRECACHE_FILE_EXTENSIONS` (js, wasm, css, html, webmanifest: the file types the worker precaches, workbox's defaults plus the localized install manifests), and `vite.config.ts` builds the worker with both (`globPatterns` comes from the extensions).

`scripts/check-precache-size.mjs` runs in the `clients` job of CI right after `pnpm build`. It reads the limit and the file types from that module (through Vite's `runnerImport`), lists the precached files from `packages/web/dist/sw.js`, adds any file under `dist/assets/` of a precached type that the manifest is missing (which is where a file over the limit ends up; a font or image was never a candidate, so it is not counted), and fails when any of them is larger than 90% of the limit. Run it locally the same way after a web build.

The settings panels (user settings, instance administration, space settings, and their mobile screens) are loaded on demand from `components/modals/lazySettingsPanels.tsx` and render inside its `SettingsPanelSuspense`. Their chunks are ordinary `.js` build assets, so the precache patterns cover them and they open offline. emoji-mart's data set is split out the same way (`utils/emojiData.ts`), but it is needed for the first render: `src/build/startupChunks.ts` adds a `modulepreload` link for it and for Discord's shortcode table to the built `index.html`, so both download alongside the main chunk, and `main.tsx` waits for them for at most one second before rendering. Past that, text shows shortcodes as written and converts when the names arrive (`useEmojiShortcodeNames` in `utils/emojiShortcodes.ts`). The game host (`GameSession`, with the iframe, its bridge and the data channel) is split out too, but mounted with the other overlays, so it is there before anyone enters a game; the full soundboard (`SoundboardController`, with its editor and shortcuts) is split the same way from `App.tsx`. Voice stays in the startup bundle on purpose: joining a call or accepting one must not wait on a chunk fetch. When the check fails, split another surface that the first screen does not need the same way.

## 2. Installing: `install.sh`

```bash
git clone https://github.com/bernardokcosta/veyvox.git && cd veyvox && ./install.sh
```

It asks for the domain and the mode, or takes them from the environment (`DOMAIN`,
`DEPLOY_MODE`, `APP_PORT`, `PUBLIC_HOST`). Then it writes `.env` with a new `JWT_SECRET`, starts the
instance, checks that it answers and prints which ports to open. In `proxy` and `tunnel` mode it
also asks for the address that reaches the machine directly, and prints what to paste into the
proxy or the tunnel. Running it again keeps every setting.

- **Is 80 or 443 free?** It asks both `ss` and `docker ps`: with Docker's userland proxy off, a
  published port has no socket to see.
- **The image** is pulled. If that fails, one that is there already is used, and otherwise it is
  built from the checkout, which needs about 4 GB of memory. `VEYVOX_BUILD=true` always builds.
  `.env` remembers which it was as `VEYVOX_INSTALL_CHANNEL`.
- **HTTPS** is checked against the Caddy on this machine with the real name and a full check of
  the certificate, because many machines cannot reach their own public address.
- **The first account that registers becomes the administrator.** The name of the instance and
  whether others may register are in the administration.

By hand: copy `.env.example` to `.env`, set `DOMAIN` and `JWT_SECRET`, and run
`docker compose up -d`.

**Settings that are gone.** `LIVEKIT_*`, `COMPOSE_PROFILES=voice`, `TELEMETRY`,
`TELEMETRY_ENDPOINT`, `DIRECTORY_ENDPOINT`, `BACKSPACE_MIN_DESKTOP_VERSION` and
`GAMES_PLUGIN_ISOLATION` are ignored. Every `BACKSPACE_*` setting of the server is read as
`VEYVOX_*` where the new name is not set.

**Web Push** needs no setup on an https server that can reach the internet.
`WEB_PUSH_ENABLED=false` turns it off. What the push services learn is in [push.md](push.md).

**Logs** of the containers are kept to 3 files of 50 MB each. The server keeps its own events in
`data/diagnostics/`, see [diagnostics.md](diagnostics.md).

## 3. Updating: `update.sh`

```
./update.sh              Update, after asking once
./update.sh --check      Say whether there is an update. Changes nothing
./update.sh --yes        Update without asking (ssh, cron)
./update.sh --no-backup  Do not copy the database first. Not recommended
```

1. It gets the newest files with `git pull --ff-only` and goes on with the newest `update.sh`. Git
   refuses to overwrite changes of yours; then only the image is updated.
2. It copies the database. If that fails, it stops.
3. It pulls or builds the image. If that fails, nothing was restarted. If it is the image that
   runs already, it stops here, because a restart ends every call.
4. It starts the new version, waits up to 180 seconds until it is healthy and compares the image
   that runs with the one it fetched.
5. If any of that is wrong it puts the image of before back.

Only the `veyvox` service is ever named, and `--remove-orphans` is never used: other programs in
the same Compose project are left alone. Do not use that option by hand either.

Clients reconnect by themselves. Open ones switch to a new web client within about a minute, and
those in a call after it.

**To stay on one version** set `VEYVOX_IMAGE_TAG` in `.env`, for example to `1.19.0`.

### Trying a pre-release

A version like `1.19.0-beta-2` is for people who want to help to find mistakes. Nobody gets it
by itself: `latest` and `./update.sh` leave it out. On an instance whose data may be lost, or
after a copy of the whole `data/` directory:

```bash
git fetch --tags && git checkout v1.19.0-beta-2
echo 'VEYVOX_IMAGE_TAG=1.19.0-beta-2' >> .env
./update.sh
```

It says that the newest files could not be fetched, because a tag has no newer ones. From 1.x this
is the move that section 4 describes, and the way back is the same. When the release is there,
delete the line from `.env` and run `git checkout master && ./update.sh`.

**For maintainers:** set the tag on the last commit of the pull request, with its CI green, and
merge the pull request only with the release. Who runs `./update.sh` gets the files of
`master`, and they have to fit the image `latest`.

## 4. From 1.x

`./update.sh` moves an instance of Veyvox 1.18.3 to 1.18.7 to this version. Accounts, messages,
files, sign-ins, bots, webhooks and settings stay.

### What happens

You run `./update.sh` as always. The script of 1.18 does its usual three steps: it gets the new
files with `git pull`, then calls `./backup.sh`, then would pull the image. `backup.sh` is a new
file by then. It copies the database with the old server, sees who called it, lets the new
`update.sh` do the rest and ends the old one. The shell may print `Terminated`; that is
expected, and in `cron` the exit code is 143 even when all went well.

The new `update.sh`, while the old server still runs:

1. copies `.env` to `.env.1.x` and renames the settings in it. The keys of LiveKit are left out,
2. fetches the image, and with it reads the whole database once to see that it can be converted,
3. checks that there is room for a second database.

Up to here nothing was stopped, and a problem ends it with the old server running. Then:

4. it stops the old server and LiveKit and starts the new one, which makes `data/veyvox.db` from
   `data/backspace.db`. The old file is only read. Nobody can use the instance meanwhile: a
   million messages took 10 seconds on a desktop computer,
5. when the new server is healthy it removes the containers `backspace` and `livekit` and says
   which ports to open.

If the new server does not become healthy, it is removed, its database is moved to
`data/backups/`, and the old containers start again. If the machine or the connection dies in the
middle, run `./update.sh` again: it finds out how far it came. Caddy is not restarted; it finds
the new server under the old name.

**Afterwards, open 50000 UDP and TCP, 7777 UDP and, if you want, 7778 UDP.** The ports of LiveKit
(3478 UDP, 7881 TCP, 50001-60000 UDP) can be closed. If `DOMAIN` leads to a tunnel or Cloudflare,
set `MEDIA_PUBLIC_HOST` and `GAME_PUBLIC_HOST`.

### When it is not that simple

| What you see | What to do |
|---|---|
| `Already running the newest image`, and it stays on 1.18 | The checkout has changes of yours, or is no git checkout, so the new files did not arrive. Run `git stash`, `git pull --ff-only`, `git stash pop`, `./update.sh`. Without git, put the files of the new version over the old ones and run `./update.sh` |
| `git stash pop` reports a conflict in the `Caddyfile` | Keep yours: `git checkout --theirs Caddyfile && git restore --staged Caddyfile && git stash drop`. It works as it is, through the old name |
| `no such service: backspace` | You used `--no-backup`, or the hand-over was interrupted. Nothing was changed. Run `./update.sh` again |
| The database is too old | The instance is older than 1.18.3. Run `git fetch --tags && git checkout v1.18.7`, `cp .env.1.x .env` if that file exists, set `BACKSPACE_INSTALL_CHANNEL=source` in `.env` so that 1.18.7 is built and not pulled, `./update.sh`, then `git checkout master && ./update.sh` |
| `BACKSPACE_IMAGE_TAG` keeps it on a version | Delete that line from `.env` and run `./update.sh` again |
| Compose finds no `veyvox` service | A Compose file of your own still calls it `backspace`. Rename it there |
| `a server still has ... open` in the log of `veyvox`, which starts again and again | `docker compose up -d` was run by hand while the old server ran. Nothing is lost: run `./update.sh` |

### Going back to 1.18

The old database is as it was when the new server started, so **what was written since then is
not in it**. In the directory of the instance:

```bash
docker compose down
git checkout v1.18.7
cp .env.1.x .env
mv data/veyvox.db data/veyvox.db.aside      # and data/veyvox.db-wal, if there is one
docker compose up -d
```

If the image of 1.18 is no longer on the machine, the last command builds it, which takes some
minutes. The files in `data/` belong to uid 1000, so `mv` may need `sudo`. `livekit.yaml` is still there.
Moving `veyvox.db` away matters: a server that finds one goes on with it instead of
converting again. To update again later: `git checkout master && ./update.sh`.

`data/backspace.db` is not needed once you are sure to stay. Delete it when you like.

## 5. Backups

A backup is a copy of the database in `data/backups/`. **Uploads are not in it.** The server goes on
meanwhile. A copy is checked before it gets its name, so a file called `veyvox-*.db` is complete.

| Copy | When | How many stay |
|---|---|---|
| `veyvox-<time>-manual.db` | `./backup.sh`, and before every update | `BACKUP_KEEP_MANUAL`, 10 |
| `veyvox-<time>-scheduled.db` | every `BACKUP_INTERVAL_HOURS`, 24 | `BACKUP_KEEP_SCHEDULED`, 7 |
| `veyvox-<time>-pre-migration.db` | a new version changes the schema | `BACKUP_KEEP_PREMIGRATION`, 5 |
| `*-pre-restore.db` | `./restore.sh`, or a move that did not work out | all, until you delete them |

If the copy before a change of the schema cannot be made, the server does not start: free some
space. `BACKUP_DISABLED=true` turns off the scheduled copies, `BACKUP_DIR` puts all of them
elsewhere. That has to be under `/app/data` or a volume you add, since nothing else can be written.

**Copies on the same disk do not survive that disk.** Copy `data/` somewhere else with a backup
program of the machine, which also takes the uploads, or let the server hand over each database
copy. `BACKUP_OFFSITE_CMD` runs in the container with the path of the copy as its last argument:

```bash
BACKUP_OFFSITE_CMD='/app/data/push-snapshot.sh'
# Where the path has to come earlier, use "$1" and end with "&& :"
BACKUP_OFFSITE_CMD='rclone copyto -- "$1" remote:veyvox/$(basename "$1") && :'
```

The image has no `rclone`, `aws` or `rsync`; build one on top of it that has the program you use.
If the command fails, the log says so and the copy stays where it is.

A copy of `data/` has to include `veyvox.db-wal` next to `veyvox.db`, also when the server is
stopped: the newest messages are only there. The files that `./backup.sh` makes are complete
by themselves.

## 6. Restoring

```bash
./restore.sh                 # list the copies
./restore.sh <name>          # put one in place
```

It reads the whole copy first, while the server still runs, and refuses a damaged one. After you
agree it stops the server, copies everything it needs next to the database, renames it into place
and starts the server.

- **A copy of this version** becomes `data/veyvox.db`. One of an older version of it is brought up to
  date when the server starts.
- **A copy of 1.x** (`backspace-*.db`) becomes `data/backspace.db`, and `veyvox.db` is moved to
  `data/backups/`. The server then converts it as it did the first time.

The database of before is always kept in `data/backups/` as `*-pre-restore.db`, so a restore can be
undone with another one. If there is a `-wal` file with the same name, the two belong together.
Everything written after the copy was made is missing from it.

## 7. Administrator

There is no account in a new instance. **The first one that registers becomes the administrator.**
If there is none left, the oldest account of a person becomes one at the next start.

A very old instance may still have the account `admin` with the password `admin123`.
Change that password in the settings of the account.

## 8. Metrics

Optional [Prometheus](https://prometheus.io/) metrics, off by default.

| Var | Default | Meaning |
|-----|---------|---------|
| `METRICS_PORT` | _(unset: off)_ | Port of the metrics listener. Must differ from `PORT`. |
| `METRICS_HOST` | `127.0.0.1` | Address it listens on. |
| `METRICS_TOKEN` | _(unset)_ | When set, every request needs `Authorization: Bearer <token>`. |

- **It has its own listener** and serves only `GET /metrics`, never on the port of the server, so
  Caddy or your proxy cannot expose it. Do not publish the port in Compose.
- **Unsafe settings do not start.** Any `METRICS_HOST` but loopback needs a `METRICS_TOKEN` of at
  least 32 characters (`openssl rand -hex 32`). If the port is taken, the server runs without
  metrics and the log says so.
- **In Docker, loopback is inside the container.** For Prometheus on the same Compose network set
  `METRICS_HOST=0.0.0.0` and a token:

```yaml
scrape_configs:
  - job_name: veyvox
    authorization:
      credentials: <METRICS_TOKEN>
    static_configs:
      - targets: ['veyvox:9464']
```

| Metric | Type | Meaning |
|---|---|---|
| `veyvox_build_info{version}` | gauge | Always 1; the label is the version that runs. |
| `veyvox_ws_connections`, `veyvox_ws_connected_users`, `veyvox_ws_sessions` | gauge | Open sockets, the accounts behind them, and sessions, which outlive a lost connection for a while. |
| `veyvox_ws_events_total{type}` | counter | Messages received on them. |
| `veyvox_http_request_duration_seconds{method,route,status}` | histogram | By route template and status class. |
| `veyvox_db_reads_total`, `veyvox_db_transactions_total`, `veyvox_db_writes_total` | counter | Work of the database. |
| `veyvox_db_readers_busy`, `veyvox_db_reads_waiting`, `veyvox_db_writes_waiting` | gauge | How busy it is. |
| `veyvox_db_size_bytes`, `veyvox_db_wal_size_bytes` | gauge | Its files. |
| `veyvox_media_workers`, `veyvox_media_workers_available` | gauge | Workers for calls there should be, and that carry calls. **Worth an alert** when they differ for minutes: a port may be taken. |
| `veyvox_media_worker_starts_total`, `veyvox_media_worker_failures_total`, `veyvox_media_calls_interrupted_total` | counter | Workers started, workers that ended by themselves, and the calls that interrupted. |
| `veyvox_media_recovery_seconds` | histogram | How long an interrupted call had no worker. Clients then need a moment to connect. |
| `veyvox_backup_last_success_timestamp_seconds{reason}`, `veyvox_backup_last_size_bytes{reason}` | gauge | The newest copy. **Worth an alert** when `scheduled` gets older than the interval. |
| `veyvox_backup_scheduled_total{result}`, `veyvox_backup_scheduled_duration_seconds` | | Scheduled copies since the start. |

No metric names a user, a space, a channel, an address or a URL. Keep it that way.

## 9. Desktop and Android releases

Desktop minimum-version enforcement has been removed. Any existing
`BACKSPACE_MIN_DESKTOP_VERSION` value is ignored, including malformed values;
it cannot prevent boot or desktop access. No database or credential cleanup is
needed. Optional app updates and release artifact verification remain enabled.

### Desktop

What the packages are and how they are made is in [clients.md](clients.md#packages). The
workflow `release.yml` has these jobs:

1. `build`: six computers, one for each system and architecture. They can only read, have no
   key, and upload the packages and nothing else.
2. `validate`: puts the ten packages together and writes the lists for Electron apps.
   `desktop-release-assets.mjs` then checks them without the program that wrote them: missing,
   additional or empty files, links, wrong versions, sizes and digests all stop the release.
3. `installed` and `installed-rpm`: replace two old Electron apps (`1.18.7` and
   `1.19.0-beta-2`) by the new packages on Windows, Ubuntu and macOS, start the new
   app and remove it; install the `.rpm` on Fedora and start the AppImage without FUSE.
4. `sign`, only for a tag: the only job with the key of the updates. It refuses a key that does
   not belong to the one in the app. The complete release has 16 files: ten packages, four
   lists for Electron apps, `veyvox-update.json` and its signature.
5. `publish`, only for a tag: the only job that can write. It waits for CI of the exact commit.

Once, before the first release: make the key and set `VEYVOX_UPDATE_KEY` and
`VEYVOX_UPDATE_SECRET`, as [clients.md](clients.md#the-signed-list) says. Without the public one
the build of a tag stops at once.

Runs of the same tag never cancel each other. The YAML parser of the scripts is the `js-yaml`
that electron-builder brings; it is not a dependency of the server.

`publish-desktop-release.mjs --prepare` resolves the existing immutable tag,
selects/creates one draft and records its numeric id; finalization explicitly
uses that id. It validates repository/tag/commit/state/notes and every existing
asset before adding missing ones, verifies GitHub SHA-256 digests (or downloads
and hashes when absent), re-lists the complete remote set and only then
publishes. Reruns reuse identical bytes; different assets or edited notes fail
without deleting/replacing/unpublishing. API credentials are sent only to fixed
GitHub API/upload hosts and never forwarded to download CDN redirects. Unknown
redirects fail. The old split v1.15.0 releases are preserved; their cause remains
unconfirmed. Fork releases do not invoke upstream-only Flatpak metadata writes.

### Android APK

Every tag also ships `Veyvox-<version>-android.apk`: the ABI-independent
Android WebView shell built from `packages/mobile` (JDK 17, Android SDK 34)
by the reusable `.github/workflows/mobile-android.yml` workflow. PR
builds sign with an ephemeral CI keystore (install-check only); tag
builds require the dedicated release-keystore secrets and fail closed
without them, so every published APK shares one certificate. The APK
travels as the `android-apk` artifact — deliberately outside the
`release-*` pattern so the desktop `validate` job keeps assembling
exactly its 16-file inventory. The build verifies package ID,
version name/code, API floor (28), manifest permissions, launcher DEX
and signature. A second job installs the digest-verified APK on an API-34
emulator and exercises the real web login and chat. The sole publisher hashes the APK
against its sidecar and uploads it to the same draft with the 16 desktop
assets through the existing API client. Publication requires the
complete remote inventory, including the exact APK bytes. Reruns reuse
matching assets and never replace mismatched ones. See
`docs/systems/mobile-native.md`.

Anonymous installer/update access and OCI revision still need independent
post-publication checks. Preserve a consistent
SQLite backup/environment/image rollback record, and restart only Veyvox.
Unavailable hardware/historical-host acceptance must remain explicit; a green
workflow is not a substitute for installed-app or active-media recovery tests.

Release-workflow PR/manual runs are read-only candidates: they build all six
platform groups and validate/assemble the real complete inventory before an
immutable version tag is created. Only a tag **push** enables the publishing
job; a manual/PR run can never create a draft or upload public release assets.
This catches problems of one platform without having to move a tag or repair an already-public partial release.
## 10. Quick reference

| Task | Command |
|---|---|
| Install | `./install.sh` |
| Update, also from 1.18 | `./update.sh` |
| Start, stop | `docker compose up -d`, `docker compose stop` |
| Is it well? | `docker compose ps`, or `curl -fsS https://<domain>/api/health` |
| Log | `docker compose logs -f veyvox` |
| Copy the database | `./backup.sh` |
| Restore a copy | `./restore.sh`, then `./restore.sh <name>` |
| Which version runs | `docker exec veyvox veyvox version` |
| Check a database | `docker exec veyvox veyvox check /app/data/backups/<name>` |
