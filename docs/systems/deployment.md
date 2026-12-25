# Deployment & Operations

## Veyvox rebrand compatibility

Veyvox 1.17.0 keeps the existing Compose project/service/container `backspace`,
`./data:/app/data`, `/app/data/backspace.db`, backup paths, `.env` and
`BACKSPACE_*` operator/build options. Update in the existing directory; a new
clone directory can create a different Compose project and must not be used as
a migration/reset shortcut. Never regenerate credentials to rebrand an instance.
The public compatibility image remains `ghcr.io/bernardokcosta/backspace`; the
workflow pins that destination rather than deriving it from the renamed GitHub
repository. OCI/source/update links identify `bernardokcosta/veyvox`.

## Operational logs (1.15.9)

Periodic frontend update checks are component-owned, single-flight and skipped
offline. Every minute the current registration is re-resolved; unregistered
workers are skipped and later replacements checked normally. Stale
`InvalidStateError` is handled; other failures warn once per registration until
success. Unmount/replacement clears the timer. Polling never activates/reloads a
worker on failure, and existing cross-tab voice locks still gate activation.
Desktop startup continues clearing service workers unchanged.

Central JSONL diagnostics live beside `DB_PATH` under `diagnostics/`, capped at
4.5 GB with oldest-first rotation. Compose caps Veyvox, LiveKit and Caddy
stdout/stderr to 50 MB × 3 files each, leaving the combined application-log budget
below 5 GB. Existing containers must be recreated for Docker limits to apply;
schedule that restart around active calls. No client log files or persistent
diagnostic queue are created. See [diagnostics.md](diagnostics.md) for privacy,
failure behavior, administration and limits on other deployment systems.

## Desktop access

Desktop minimum-version enforcement has been removed. Any existing
`BACKSPACE_MIN_DESKTOP_VERSION` value is ignored, including malformed values;
it cannot prevent boot or desktop access. No database or credential cleanup is
needed. Optional app updates and release artifact verification remain enabled.

## Verified desktop publication

The release matrix builds with `--publish never`, contents-read permission and
no publishing token. Every platform verifies packaged fork-owned
`app-update.yml`, the exact expected installers/manifests, fuses and (macOS)
bundle signatures before uploading its immutable artifact. Windows also
verifies each target-only native capture addon. A required matching-host native
workflow and successful main-branch CI for the exact tag commit gate the sole
contents-write publisher. Tag-scoped concurrency never cancels an active upload.

`desktop-release-assets.mjs` rejects absent/extra/empty assets, duplicate or
nested basenames, symlinks, unsafe updater references, wrong versions and
size/SHA-512 mismatches. Four artifact directories are inspected separately
before exclusive assembly into the exact 16-file release inventory. Its YAML
parser is build-time `js-yaml` already pinned via electron-builder, not a server
dependency. `verify-desktop-build.mjs` checks real outputs and packaged publisher
identity even when publication is disabled.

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

Release-workflow PR/manual runs are read-only candidates: they build all four
platform groups and validate/assemble the real complete inventory before an
immutable version tag is created. Only a tag **push** enables the publishing
job; a manual/PR run can never create a draft or upload public release assets.
This catches platform-specific `--publish never` output issues without having
to move a tag or repair an already-public partial release.

Operator- and contributor-facing reference for hosting Veyvox: the Docker build pipeline, admin bootstrap, database backup/restore, image pinning, and the relevant environment variables.

Source files:
- `Dockerfile` -- multi-stage build (builder → runtime)
- `docker-compose.yml` -- base stack: `backspace` + `caddy` (+ optional `livekit`) services, healthcheck
- `docker-compose.proxy.yml` -- proxy/tunnel overlay: publishes the app on `127.0.0.1:APP_PORT` and drops Caddy
- `.github/workflows/docker-publish.yml` -- multi-arch (amd64+arm64) GHCR image publish
- `.github/workflows/ci.yml` (`build-image` job) -- builds the amd64 image on every PR and push to master, boots and scans it, without pushing it, so a Dockerfile that no longer matches the build scripts fails before a tag does (1.1.0 shipped without an image for that reason)
- `Caddyfile` -- reverse proxy / auto-HTTPS config (All-in-One mode only)
- `install.sh` -- interactive first-time setup, mode-aware (allinone / proxy / tunnel)
- `deploy.sh` -- rsync + rebuild to Heidi's two boxes (hosts overridable in the git-ignored `.deploy.local`)
- `update.sh` -- operator update: snapshot, fetch, restart, verify, roll back
- `backup.sh` / `restore.sh` -- manual snapshot + restore tooling (host side)
- `packages/server/src/config.ts` -- `config.backup.*` env parsing
- `packages/server/src/utils/backup.ts` -- `createSnapshot` / `writeSnapshot` (VACUUM INTO, check, rename), `sweepPartialSnapshots`, `listSnapshots`, `pruneSnapshots`, off-box hook
- `packages/server/src/utils/backupWorker.ts` -- scheduled-snapshot interval worker
- `packages/server/src/db/index.ts` -- pre-migration snapshot trigger + WAL-checkpointing shutdown
- `packages/server/src/db/migrationRunner.ts` -- `readMigrationState` (which migrations are pending), `runMigrations`
- `packages/server/src/db/migrate.ts` -- `ensureDefaults` (admin recovery net)
- `packages/server/src/routes/auth.ts` -- first-user-becomes-admin bootstrap
- `packages/server/src/scripts/snapshot.ts` -- snapshot CLI entrypoint: manual, and `scheduled` for the worker's child process
- `packages/server/src/utils/metrics.ts` -- optional Prometheus listener (`config.metrics`)
- `scripts/load/` -- load-test tools, run by hand (see its README)
- `packages/server/src/scripts/remediate-seed-admin.ts` -- legacy seed-admin password rotation

**Out of scope:** voice/LiveKit operational tuning (see `docs/systems/voice.md`) and upload/storage janitor (see `docs/systems/uploads.md`). Federation is retired, not a deployment mode.

---

## 1. Pipeline Overview

Veyvox ships as a single application container. In the default **All-in-One** deployment it is fronted by the bundled Caddy (automatic HTTPS); behind an operator's own reverse proxy or a tunnel, Caddy is dropped and the container is published on a host loopback port instead (see [Deployment modes](#deployment-modes) below). The application image is a **prebuilt multi-architecture image published to GHCR** — `docker compose pull` (install.sh's default path) fetches `ghcr.io/bernardokcosta/backspace` for `linux/amd64` or `linux/arm64`, so weak/ARM hosts skip the heavy local build; a from-source build is the fallback when the image can't be pulled.

### Prebuilt image (GHCR)

`.github/workflows/docker-publish.yml` builds and pushes the application image to `ghcr.io/bernardokcosta/backspace` on every `v*` tag (and on manual `workflow_dispatch`). It is deliberately **separate from** the desktop-installer workflow (`release.yml`): the two share the `v*` tag trigger but build entirely different artifacts and must not be entangled.

- **Multi-arch.** `docker/setup-qemu-action` + `buildx` build `linux/amd64,linux/arm64` in one push, so a Raspberry Pi pulls a native image instead of cross-building (the Vite build OOMs small ARM boxes).
- **Tags.** `docker/metadata-action` derives `{version}`, `{major}.{minor}`, `latest` (on `v*` tags), and `sha-<short>`. A `workflow_dispatch` with an extra `tag` input publishes that tag too (e.g. `latest` without cutting a release).
- **AGPL § 13 commit stamping is preserved.** The workflow resolves `git rev-parse --short HEAD` and passes it as `--build-arg BACKSPACE_COMMIT=…`, exactly like `install.sh`/`deploy.sh`, plus OCI labels (`source`, `licenses=AGPL-3.0-only`, `revision`). The pulled image therefore advertises its exact source version via `GET /api/instance/info`.
- **Auth.** The push authenticates with the built-in `GITHUB_TOKEN` (`permissions: packages: write`). The GHCR package must be set **public** once for unauthenticated `docker pull` to work.
- **Compose wiring.** `docker-compose.yml` declares **both** `image: ${BACKSPACE_IMAGE:-ghcr.io/bernardokcosta/backspace}:${BACKSPACE_IMAGE_TAG:-latest}` **and** `build: .`. `pull`/`up` uses the image; `up --build` (deploy.sh, or install.sh's fallback) builds from source and tags the result under the same ref. Operators pin a version or point at a fork's registry via `BACKSPACE_IMAGE` / `BACKSPACE_IMAGE_TAG`.

### Deployment modes

One installer, three modes, recorded as `DEPLOY_MODE` in `.env`. `install.sh` auto-detects (and, when ambiguous, prompts); a non-interactive run honors an explicit `DEPLOY_MODE`.

| Mode | Ports 80/443 | Topology | TLS | Voice |
|------|--------------|----------|-----|-------|
| `allinone` (default) | must be free | base `docker-compose.yml`: `backspace` + `caddy` (+ `livekit`) | bundled Caddy (Let's Encrypt) | ✅ with UDP media ports open |
| `proxy` | already taken | base **+** `docker-compose.proxy.yml`: `backspace` on `127.0.0.1:APP_PORT`, no Caddy | operator's reverse proxy | ✅ if operator proxies `/livekit` and opens media ports |
| `tunnel` | already taken | same overlay as `proxy` | tunnel provider (Cloudflare, Tailscale…) | ❌ WebRTC/UDP can't traverse a tunnel |

**The overlay (`docker-compose.proxy.yml`).** Layered on top of the base file it (1) publishes `backspace` on `127.0.0.1:${APP_PORT:-8080}:${PORT:-3000}` — loopback only, so nothing is exposed on a public interface — and (2) parks `caddy` in an inert profile (`_proxy_mode_no_caddy`) that is never activated, so Caddy does not start. The base file is unchanged, so All-in-One (`docker-compose.yml` alone) behaves exactly as before.

**`COMPOSE_FILE` wiring.** In proxy/tunnel mode install.sh writes `COMPOSE_FILE=docker-compose.yml:docker-compose.proxy.yml` into `.env`. Docker Compose reads `COMPOSE_FILE` from `.env`, so **every** later `docker compose …` command in the directory transparently uses both files — the operator (and the update commands) never need `-f` flags. All-in-One leaves `COMPOSE_FILE` unset (defaults to `docker-compose.yml`).

**Server proxy-awareness.** The server uses `TRUSTED_PROXY_HOPS` (default 1) to bound how far Fastify reads `X-Forwarded-*`. Set `TRUSTED_PROXY_ADDRESSES` to a comma-separated list of proxy IPs or CIDRs as seen from the application to require an address match at every trusted hop. For example, a single loopback proxy can use `TRUSTED_PROXY_ADDRESSES=127.0.0.1,::1`. Leaving the list unset preserves the previous hop-only behavior for existing deployments. Direct access should use `TRUSTED_PROXY_HOPS=0`. `getPublicOrigin()` uses `https://${DOMAIN}` whenever `DOMAIN` is set and `PUBLIC_ORIGIN` is unset.

**Trusted hop count (`TRUSTED_PROXY_HOPS`).** Configure the actual trusted reverse-proxy count in `.env`, default **1**, rather than trusting every forwarded address. `config.ts` refuses non-integers, negatives and values above 4 at boot; blank uses the default (web-security.md §9). `install.sh` preserves an explicit value and comments the generated default. Compose passes `.env` via `env_file`. The count controls `request.ip`, request logging and IP-keyed rate limits; set it accurately for the deployment rather than accepting a client's leftmost forwarded address. Native account-keyed budgets remain separate (api.md).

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

**Custom public port.** Put a non-443 public port in `DOMAIN` (`chat.example.com:1443`). Native durable URLs use `getPublicOrigin()` (`PUBLIC_ORIGIN` override, else `https://DOMAIN`); generated LiveKit URLs also retain the configured port. Only installer `proxy` mode supports a custom port: `allinone` needs 80/443 for issuance and `tunnel` uses the provider's 443 edge. The installer splits `DOMAIN_HOST`/`DOMAIN_PORT` for DNS checks/snippets. Pass `Host` unchanged (`$http_host`, not nginx's port-stripping `$host`). The server never derives durable URLs from request Host; tus Location is relative (uploads.md).

**Voice per mode.** LiveKit media is WebRTC over UDP and never flows through the HTTP proxy/tunnel — the media ports (`3478/udp` TURN, `7881/tcp` fallback, `50000-60000/udp` media) must be reachable from clients directly. All-in-One proxies LiveKit *signaling* through Caddy (`/livekit` → `host.docker.internal:7880`); a reverse-proxy operator must replicate that route (`/livekit` → `127.0.0.1:7880`, prefix stripped) **and** open the media ports. Over a tunnel, voice is unavailable and install.sh force-disables it. See `docs/systems/voice.md` for LiveKit tuning.

### Build: multi-stage Dockerfile

`Dockerfile` has three stages:

1. **`deps`** (`node:24-slim`): enables pnpm via corepack and produces the production dependency tree with `pnpm install --prod --frozen-lockfile` (`tsx` is a server runtime dependency). This is the only stage that installs `better-sqlite3`. It carries no C toolchain: the prebuilt binary ships inside the npm package and nothing is compiled.
2. **`builder`** (`node:24-slim`): installs just the frontend's dependency subset with `pnpm install --frozen-lockfile --filter @veyvox/web...`, copies `shared`/`web` source, and runs `pnpm --filter @veyvox/web build` to produce the static frontend (`packages/web/dist`). The filter keeps the server's dependencies out of this stage, so no toolchain is needed here either.
3. **`runtime`** (`node:24-slim`): applies Debian security updates (`apt-get upgrade`) and installs `ffmpeg` (media) + `gosu` (privilege drop) only, with **no C toolchain**. Copies the production `node_modules` from `deps`, `shared` + `server` source, and the prebuilt `web/dist` from `builder`, creates `/app/data/uploads`, and runs the server **as the non-root `node` user** via `docker-entrypoint.sh` (which chowns `/app/data` as root, then `exec gosu node`) with `node --disable-sigusr1 --import tsx/esm src/index.ts` from `/app/packages/server` (the flag keeps other processes, such as a game plugin, from opening the server's debugger with a signal). It runs no `pnpm install` of its own.

**No package manager ships in the runtime stage.** It installs nothing from a registry, so `pnpm` is not activated there and the `npm`/`npx` that `node:24-slim` bundles are deleted. Both used to ride along unused, and together they accounted for 17 of the image's 20 fixable HIGH/CRITICAL scan findings, in code that never executed (see [security-scanning.md](security-scanning.md)). Anything a future change needs to install at build time belongs in `deps`, copied into `runtime` the way `better-sqlite3` already is.

**Why the `deps` stage exists.** It keeps the dependency install in one place, so the runtime stage copies a finished `node_modules` and runs no install of its own.

**Why the base is Node 24.** Node 20 reached end of life on 2026-04-30. Node 24 is the existing `.nvmrc`, Docker and CI line; a Node 26 image migration remains a separate measured change, not an accidental consequence of dependency cleanup. The `Dockerfile` comment above each stage records the exact version of the current pin (24.24.0).

**Why the image carries no C toolchain.** `better-sqlite3` 13.x is an N-API addon (`NAPI_VERSION=10`, which is why it declares `engines.node: >=22`) and publishes its prebuilt binaries inside the npm package itself: `prebuilds/linux-x64.node`, `linux-arm64.node`, the musl pair, darwin and win32. The binary is not tied to one Node ABI, so a Node major bump within the supported range needs no new asset, and the install downloads nothing beyond the package. That is why the `deps` stage installs neither `python3`, `make` nor `g++`, and it is also why the root `package.json` lists `better-sqlite3` under `pnpm.ignoredBuiltDependencies` rather than `onlyBuiltDependencies`: the package still carries a `binding.gyp`, and pnpm runs `node-gyp rebuild` on sight of one regardless of the package's `gypfile: false`, which on an image with no Python fails the build. Ignoring the build script is the correct call because there is nothing to build. Before changing the base again, confirm the `better-sqlite3` release still ships `prebuilds/linux-x64.node` and `prebuilds/linux-arm64.node` (`npm pack better-sqlite3@<version>` and list the tarball) and that its `engines.node` still admits the new major. If a future version drops a prebuild, the build fails at import time inside the container rather than falling back to a compile, and the toolchain has to come back together with the `onlyBuiltDependencies` entry.

Root `engines.node` is `^22.22.2 || ^24.15.0 || >=26.0.0`, matching the jsdom 31 toolchain. Node 20/23/25 and earlier 22/24 minors are not advertised as supported. CI validates Node 24 only, matching `.nvmrc` and Docker; declared compatibility does not imply Node 22/26 CI measurements. Existing native rebuild/fuses requirements are below these floors; no Workers workspace is active.

**All three `FROM` lines are pinned by digest.** The digest is the one for the multi-arch index, not for a single platform's manifest, so the same pin resolves on `linux/amd64` and `linux/arm64`. The human-readable tag stays in the reference (`node:24-slim@sha256:...`) and the exact Node version is recorded in the comment above each stage. Renewing the pin means resolving the index digest again, `docker buildx imagetools inspect node:24-slim --format '{{.Manifest.Digest}}'`, and confirming the new image's Node major is still inside `better-sqlite3`'s `engines.node` range.

The server is run through `tsx` (no separate transpile step); TypeScript is executed directly at runtime.

**AGPL § 13 commit injection.** The runtime stage declares `ARG BACKSPACE_COMMIT` + `ENV BACKSPACE_COMMIT=$BACKSPACE_COMMIT` so the running build's git commit is baked into the image and read by `config.commit` (exposed via `GET /api/instance/info`). `docker-compose.yml` also declares it under `build.args: { BACKSPACE_COMMIT: ${BACKSPACE_COMMIT:-} }` (so a bare `docker compose build` picks it up from the environment). Both first-party build paths capture `git rev-parse --short HEAD` and feed it to the build:

- **`install.sh`** (the public first-time path) reads the commit from the checkout the operator cloned and passes it explicitly as `docker compose build --build-arg BACKSPACE_COMMIT=<sha>`. `--build-arg` is used instead of an exported env var because it survives the sudo/non-sudo `$COMPOSE` split (an exported var would be stripped by `sudo`). A tarball install (no `.git`) yields an empty arg → `null`.
- **`deploy.sh`** captures the commit locally (the remote has no `.git` after rsync) and exports it inline before the remote `docker compose up -d --build`.

Empty/unset → `config.commit` is `null` (local dev, tarball install, or git unavailable). The source URL itself is `config.sourceCodeUrl` (env `BACKSPACE_SOURCE_URL`, default this fork) — operators with their own further fork MUST set it to their fork.

### Web bundle and the precache limit

The frontend's service worker (vite-plugin-pwa, `generateSW`) precaches the whole build so the app starts offline. Workbox leaves any file larger than `maximumFileSizeToCacheInBytes` out of the precache manifest with only a build warning, so a main chunk that outgrows the limit silently stops being cached. The limit is defined once, as `PRECACHE_MAX_FILE_BYTES` in `packages/web/src/build/precache.ts`, next to `PRECACHE_FILE_EXTENSIONS` (js, wasm, css, html, webmanifest: the file types the worker precaches, workbox's defaults plus the localized install manifests), and `vite.config.ts` builds the worker with both (`globPatterns` comes from the extensions).

`scripts/check-precache-size.mjs` runs in CI's build job right after `pnpm build`. It reads the limit and the file types from that module (through Vite's `runnerImport`), lists the precached files from `packages/web/dist/sw.js`, adds any file under `dist/assets/` of a precached type that the manifest is missing (which is where a file over the limit ends up; a font or image was never a candidate, so it is not counted), and fails when any of them is larger than 90% of the limit. Run it locally the same way after a web build.

The settings panels (user settings, instance administration, space settings, and their mobile screens) are loaded on demand from `components/modals/lazySettingsPanels.tsx` and render inside its `SettingsPanelSuspense`. Their chunks are ordinary `.js` build assets, so the precache patterns cover them and they open offline. emoji-mart's data set is split out the same way (`utils/emojiData.ts`), but it is needed for the first render: `src/build/startupChunks.ts` adds a `modulepreload` link for it and for Discord's shortcode table to the built `index.html`, so both download alongside the main chunk, and `main.tsx` waits for them for at most one second before rendering. Past that, text shows shortcodes as written and converts when the names arrive (`useEmojiShortcodeNames` in `utils/emojiShortcodes.ts`). The game host (`GameSession`, with the iframe, its bridge and the data channel) is split out too, but mounted with the other overlays, so it is there before anyone enters a game; the full soundboard (`SoundboardController`, with its editor and shortcuts) is split the same way from `App.tsx`. Voice stays in the startup bundle on purpose: joining a call or accepting one must not wait on a chunk fetch. When the check fails, split another surface that the first screen does not need the same way.

### Container hardening (non-root)

The runtime image runs as the unprivileged `node` user (uid 1000), not root. On
container start, `docker-entrypoint.sh` runs as root only long enough to `chown`
the `./data` bind mount to `node` (only entries not already node-owned, so it is
near-instant after the first boot), then drops privileges via `gosu` and execs the
server. The build toolchain (`python3`/`make`/`g++`) is not installed in the
runtime stage. `sharp` and `better-sqlite3` both load prebuilt binaries that
are installed in the separate `deps` stage and copied in, so neither needs a
compiler at any stage.
That keeps the runtime attack surface small. `ffmpeg` remains (a real runtime
dependency).

The published image carries an SBOM and SLSA provenance attestation, and the
amd64 image is scanned by Trivy before publish: a fixable HIGH or CRITICAL
finding blocks it. Note: only the
amd64 image is scanned; the arm64 image is published unscanned.

**Game plugins** run in child Node processes, started with the first room of a
game and stopped a minute after the last one (about 75 MB each while running).
They need no extra port, volume or capability. See
[games-platform.md](games-platform.md#33-process-isolation).

| Var | Default | Meaning |
|-----|---------|---------|
| `GAMES_PLUGIN_ISOLATION` | `process` | `inline` runs game code inside the server process, without containment. Any other value stops the server from starting. |
| `GAMES_PLUGIN_MEMORY_MB` | `128` | V8 heap limit of one game process (at least 32). It is also killed above this plus 160 MiB of resident memory. |

**Minimum Docker version:** the attestation-bearing multi-arch image requires a
reasonably modern Docker to `pull` cleanly (Docker Engine 24+ recommended).
Very old daemons (≤ 20.10) may mishandle the `unknown/unknown` attestation
manifests. New installs via `install.sh` (get.docker.com) are fine.

**Upgrade note for existing self-hosters:** on the first start of the hardened
image, the contents of your host `./data` directory are chowned to uid 1000. This
is expected and idempotent. On an instance with a large `uploads/` tree on slow
storage (e.g. a Pi on SD), the **first** restart after upgrade may take noticeably
longer as this one-time chown runs before the server starts; subsequent boots only
touch not-yet-node-owned entries and are near-instant. If you previously accessed
`./data` on the host as a different user, adjust host-side access accordingly. `./restore.sh` continues to
work — it swaps files inside a throwaway root container, and root can rewrite the
now uid-1000-owned files.

**Release-gate (maintainer):** before the first `v*` tag that ships this image,
do a real `docker compose pull && docker compose up -d` on both an amd64 host and
the arm64 Pi to confirm the attestation-bearing image pulls cleanly on the actual
deployment Docker versions, and that the container boots non-root with a writable
`./data` on real Linux (the macOS Docker Desktop bind-mount ownership display is
not representative of Linux behaviour).

### Run: `docker compose up -d --build`

`docker-compose.yml` defines:

| Service | Image / Build | Role |
|---------|---------------|------|
| `backspace` | `build: .` | The application server. Binds `./data:/app/data` (DB + uploads + backups), reads `.env`, sets `DB_PATH=/app/data/backspace.db` and `UPLOAD_DIR=/app/data/uploads`. `restart: unless-stopped`. |
| `caddy` | `caddy:2.11.9-alpine` | Reverse proxy with automatic HTTPS. Owns ports 80/443. `depends_on: backspace` with `condition: service_healthy`. |
| `livekit` | `livekit/livekit-server:v1.9.11` | Voice/video SFU. `network_mode: host`. Activated only when `COMPOSE_PROFILES=voice`. |

**Health-gated startup.** The `backspace` service declares a healthcheck that polls `/api/health` (a route registered in `packages/server/src/index.ts`) every 30 s with a 30 s `start_period`. Caddy does not start proxying until the app reports healthy, so a deploy never routes traffic to a half-initialized server. The same healthcheck is duplicated in the `Dockerfile` `HEALTHCHECK` directive so the container reports health even when run outside Compose.

### Caddy

`Caddyfile` reads `{$DOMAIN}` from the container environment (injected by Compose from `.env`) and:
- Strips a `/livekit/*` prefix and reverse-proxies LiveKit signaling to `host.docker.internal:7880` (LiveKit runs in host networking).
- Reverse-proxies everything else — API, WebSocket, and the static frontend — to `backspace:3000` over Docker's internal network.

Caddy provisions and renews TLS certificates automatically for `DOMAIN`; the persisted ACME state lives in the `caddy-data` / `caddy-config` named volumes.

### First-time setup: `install.sh`

`./install.sh` is the interactive installer for a fresh Linux host. It prompts for the domain, whether to enable voice, and an instance name (each skippable via the `DOMAIN` / `ENABLE_VOICE` / `INSTANCE_NAME` env vars for a non-interactive run), generates a `JWT_SECRET`, writes `.env`, optionally configures LiveKit (`livekit.yaml` + `COMPOSE_PROFILES=voice`), and brings the stack up.

**Mode selection.** Before configuring, it determines the deployment mode (precedence: explicit `DEPLOY_MODE` env → existing `.env` → auto-detect + prompt). Auto-detection checks whether ports 80/443 are free — and does so **Docker-aware**: it consults both `ss` *and* `docker ps` published ports, because a host running Docker with the userland proxy disabled DNATs 80/443 via iptables with **no listening socket for `ss` to see** (a box whose Caddy already owns those ports would otherwise be misread as "ports free"). When 80/443 are free it offers All-in-One (default); when taken it never dead-ends — it explains what holds them and steers to `proxy`/`tunnel`. In proxy/tunnel mode it auto-picks a free loopback `APP_PORT` (scanning past commonly-taken 3000/8080), defaults `MAX_UPLOAD_SIZE` to 90 MB for `tunnel` (Cloudflare's 100 MB body cap; an explicit or existing value wins), and force-disables voice for `tunnel`.

**Image acquisition.** By default it pulls the prebuilt image (`docker compose pull backspace`). If the pull fails but a usable image is already present on the host (a prior run, an air-gapped `docker load`, or a previous from-source build tagged under the ref) it uses that copy rather than forcing a needless rebuild; only if neither pull nor a local image is available does it fall back to `docker compose build` (or when `BACKSPACE_BUILD=true` forces a source build, e.g. a fork). The commit is captured from the checkout and passed as `--build-arg BACKSPACE_COMMIT=<sha>` on the build path.

**Reverse-proxy / tunnel output.** In proxy/tunnel mode the post-deploy check verifies the app answers on `127.0.0.1:APP_PORT` (TLS is the operator's edge's job, not ours to test), and the summary prints paste-ready nginx / Caddy / Traefik snippets (proxy) or a `cloudflared` ingress rule (tunnel), each with WebSocket upgrade, `X-Forwarded-*`, and a body-size cap matching `MAX_UPLOAD_SIZE` already correct — plus the `/livekit` route and media ports when voice is on.

**Post-install HTTPS reachability check.** The container healthcheck only proves the app is up *inside* Docker — not that `https://DOMAIN` actually works, which additionally requires Caddy to have obtained a publicly-trusted certificate (DNS pointing here **and** ports 80/443 reachable from the internet). After the stack is healthy, the installer verifies this and reports it honestly instead of always printing success:

- It polls `curl -fsS --resolve DOMAIN:443:127.0.0.1 https://DOMAIN/api/health` for ~30 s. Using `--resolve` connects to the **local** Caddy while presenting the real SNI/Host and performing full certificate verification, so a pass proves a valid public cert is installed *and* the app answers over TLS. This is deliberately **hairpin-safe**: many self-hosted boxes cannot reach their own public address (router NAT hairpin), so a plain external self-request would false-negative even when the site is fine for everyone else.
- **Live** → the summary shows `HTTPS: Live`. **Not live yet** → `HTTPS: Not live yet` plus guidance (point DNS here, open/forward ports 80/443, watch `docker compose logs -f caddy`); Caddy keeps retrying and HTTPS comes up automatically once both are in place.

**Retired variables.** `TELEMETRY`, `TELEMETRY_ENDPOINT` and `DIRECTORY_ENDPOINT`
in an old `.env` are ignored: no usage ping and no directory worker, proxy or
document starts. No operator opt-out is needed; do not erase instance data over
them. See [telemetry.md](telemetry.md) and [directory.md](directory.md).

### Redeploy: `deploy.sh [pi|vm|all]`

`./deploy.sh` is Heidi's redeploy helper for two live instances, a Raspberry Pi and a VM. The committed hosts and paths are placeholders; put the real ones in a git-ignored `./.deploy.local`, which the script sources. It does **not** build locally; it `rsync`s the working tree to the target (excluding `node_modules`, `.env`, `data/`, build output, and a list of local-only paths) and then runs `docker compose up -d --build` on the remote so the image is rebuilt in place. Targets:

| Arg | Target |
|-----|--------|
| `pi` / `--local` / `--remote` | Raspberry Pi (auto-detects LAN vs. public DNS, or forced) |
| `vm` / `beta` / `orbit` | Beta VM |
| `all` / `both` (default) | Both, in parallel |

The `data/` directory is excluded from the rsync, so application data on each box is never overwritten by a deploy.

### Web Push

Works without setup on an https server that can reach the internet: browsers whose
users turned notifications on are sent encrypted pushes through their maker's push
service. `WEB_PUSH_ENABLED=false` in `.env` turns it off. What that service learns is
in [push.md](push.md), "What leaves the server".

### Update a running instance: `update.sh`

The operator-facing update path, and what the admin Updates panel points at.

```
./update.sh              Update, with one confirmation prompt
./update.sh --check      Report whether an update exists. Changes nothing
./update.sh --yes        Update without prompting (ssh, cron)
./update.sh --no-backup  Skip the pre-update snapshot. Not recommended
```

Sequence:

1. **Preflight.** Docker reachable (falls back to `sudo` the way `install.sh` does), Compose v2 present, `.env` and `docker-compose.yml` present, and the compose project actually defines a `backspace` service. `COMPOSE_FILE` lives in `.env`, so proxy and tunnel installs resolve both files with no `-f` flags.
2. **Record the rollback point.** `docker inspect` for the running container's image ID. Refuses to proceed if it cannot determine one.
3. **Resolve the target reference.** `docker compose config --images backspace`, which is **not** necessarily the reference the running container was created from. An operator who repins `BACKSPACE_IMAGE_TAG` changes the former without touching the latter, and rolling back against the running container's reference would restore the old image under a name compose no longer looks at, bringing the failed version straight back up.
4. **Refresh the checkout, tolerantly.** No `.git` (an rsync-deployed host) says so and carries on. A dirty tree or a diverged branch refuses to pull, says why, and carries on. Local edits are never clobbered, and the image update still applies.
5. **Back up.** Calls `./backup.sh`. **The one step whose failure is fatal**, because everything after it is only safe to attempt because it happened.
6. **Fetch.** `docker compose pull backspace`, or `docker compose build backspace` on a from-source install, chosen from `BACKSPACE_INSTALL_CHANNEL` and falling back to inferring it from the image reference.
7. **Skip a no-op.** If the fetched image ID equals the recorded one, report and exit 0 without restarting. Restarting a chat server for nothing disconnects everyone in a voice call.
8. **Restart.** `docker compose up -d backspace`. **The service is named explicitly and `--remove-orphans` is never passed.** Compose actively suggests that flag on hosts running other containers in the same project, and following it would delete them. Both live instances run co-hosted services behind the same Caddy, so this is a real deletion, not a hypothetical one.
9. **Health gate.** Polls `docker inspect` for `healthy`, up to 180s. The compose healthcheck is `interval: 30s, retries: 5, start_period: 30s`, so anything under roughly 120s would produce false failures. On timeout it prints the container state, the last health-probe output, and the tail of the logs.
10. **Verify the new image is running.** Compares the container's image ID with the one just fetched or built. A container that comes up healthy while still running the old code is a failed update, and this is the only check that catches it. The version from `/api/instance/info` is reported, but an unchanged one is not a failure: a source build of newer commits, or a rebuilt image of the same release, keeps its version. Only when the image IDs cannot be read does an unchanged version count as a failed update.
11. **Roll back on failure.** Re-tags the recorded image ID to the target reference, `up -d backspace`, waits for healthy, and reports both the failure and the restored version. It then warns that the local tag now points at the previous image and should be restored with `docker compose pull backspace` once the problem is fixed.

`--check` is read-only. It reports the running version and the install channel, then looks up the latest release tag from the GitHub API with `curl` or `wget` and compares. It touches no Docker state and degrades to a plain statement of the running version when neither tool is available.

**Rehearsed end to end** on a live throwaway instance before shipping: a real update, a no-op re-run, and a deliberately broken update (image repinned at `alpine:3.20`) that failed the health gate and rolled back to a healthy instance on the previous image. Co-hosted containers were untouched throughout.

Two shell traps this script exists on the far side of, worth knowing before editing it:

- **`grep -q` under `set -o pipefail`.** `grep -q` exits at its first match, which SIGPIPEs the upstream command and fails the pipeline. `docker compose config --services | grep -qx backspace` reported "no backspace service" against a compose file whose *first* listed service is backspace. Membership is now tested with a bash `contains_line` helper. The same applies to any `… | head -1` without a trailing `|| true`.
- **`sed -i`** differs between GNU and BSD. `install.sh`'s `record_install_channel` rewrites `.env` through a temp file instead.

---

## 2. Admin Bootstrap

**There is no default/seed admin account.** A fresh instance starts with zero users. Admin is granted by registration order, with a recovery net for the case where every admin is later deleted.

### First registered user becomes admin

In `packages/server/src/routes/auth.ts`, registration computes:

```ts
const userCount = db.select().from(schema.users).all().length;
const isFirstUser = userCount === 0;
// ...
isAdmin: isFirstUser ? 1 : 0,
```

The first native registration on an empty instance is created with `isAdmin = 1`. Request metadata cannot choose another identity/admission path or grant later registrants admin privileges. The operator registers the first account after install to obtain admin rights — no credentials are printed, shipped, or stored anywhere.

### Recovery net: `ensureDefaults` re-promotes the earliest user

`ensureDefaults` (`packages/server/src/db/migrate.ts`) runs on **every boot**, after migrations. Among its idempotent invariants:

```ts
const anyAdmin = db.prepare('SELECT id FROM users WHERE is_admin = 1 LIMIT 1').get();
if (!anyAdmin) {
  const firstUser = db.prepare('SELECT id FROM users ORDER BY created_at ASC LIMIT 1').get();
  if (firstUser) db.prepare('UPDATE users SET is_admin = 1 WHERE id = ?').run(firstUser.id);
}
```

If the instance ever ends up with **no admins** (e.g. the sole admin deleted their account), the next restart promotes the earliest-registered remaining user to admin. Deleted accounts, whose rows stay in `users`, and bots are neither promoted nor counted as an existing admin. It does **not** run when an admin already exists, so it never overrides the operator's chosen admin set during normal operation.

### Seed-admin remediation (legacy instances only)

Instances installed **before** the no-seed-admin change still carry a local `admin` account whose password may be the old default `admin123`. That account cannot simply be deleted — the seeded admin **owns the default space**, so removing it would orphan the space. Instead, rotate its password with the remediation script:

```bash
docker exec -w /app/packages/server backspace \
  node --import tsx/esm src/scripts/remediate-seed-admin.ts
```

Behavior (`packages/server/src/scripts/remediate-seed-admin.ts`):

- **Targets only the native seed admin** — `username = 'admin'` and `is_admin = 1`. Ordinary non-admin accounts are never touched.
- **Rotates only `admin123`.** It verifies the current hash against `admin123`; if the password has already been changed, it is a **no-op** ("nothing to do"). It is fully idempotent — safe to run repeatedly.
- **Never deletes** the account (the default-space ownership constraint above).
- On rotation it generates a 24-character random password, updates the hash, prints the new password to stdout, **and** writes it to `data/seed-admin-rotated.txt` (mode `0600`, **root-owned** — the script runs via `docker exec`, which bypasses the entrypoint's gosu drop and runs as root, so this file is uid 0 until the next container restart re-chowns it). **Store the password somewhere safe, then delete `data/seed-admin-rotated.txt`** (a non-root host user may need `sudo`).

> **Note — sessions are not invalidated.** Rotation changes the stored password hash only; it does **not** revoke existing JWTs. An already-logged-in admin session survives until the token expires (`JWT_EXPIRES_IN`, default 30 days). Rotation closes off *future* logins with the old password; it does not eject a currently active session. If you must terminate live sessions immediately, rotate `JWT_SECRET` (which invalidates **all** tokens instance-wide) and restart.

Remediation applies only to pre-change instances; newly installed instances never have a seed admin and need none of this.

---

## 3. Database Backups

Veyvox takes **DB-only** SQLite snapshots via `VACUUM INTO`, which produces a consistent, fully-checkpointed copy of the live database while other connections keep writing. Snapshots live in `data/backups/` (configurable). Uploads and other files under `data/` are **not** included — see the same-disk limitation below.

### Triggers

| Trigger | Where | Reason tag | When |
|---------|-------|-----------|------|
| **Pre-migration** | `packages/server/src/db/index.ts` (`initDatabase`) | `pre-migration` | On startup, **only when a migration is actually pending** or a boot pass is about to rewrite rows (see gating). |
| **Scheduled** | `packages/server/src/utils/backupWorker.ts` (`startBackupWorker`) | `scheduled` | Every `BACKUP_INTERVAL_HOURS`, via an `unref`'d `setInterval`, in a child process. |
| **Manual** | `./backup.sh` → `src/scripts/snapshot.ts` | `manual` | On demand by the operator. |

Snapshot filenames encode a millisecond-precision UTC timestamp and the reason tag — `backspace-<ts>-<reason>.db` — so they sort chronologically and never collide (`createSnapshot` disambiguates with a counter on the rare same-millisecond collision, since `VACUUM INTO` refuses to overwrite an existing file).

### How a snapshot is written

`VACUUM INTO` writes to `<final name>.<pid>.partial`. The copy is then opened read-only, checked with `PRAGMA quick_check`, flushed to disk (SQLite does not flush a `VACUUM INTO` target) and only then renamed to its final name. So a file named `backspace-*.db` is always complete: a killed process, a full disk or a damaged copy throws, removes the partial file, and never evicts an older snapshot from retention. A partial file left by a killed process is not listed anywhere and is removed before the next snapshot, once its process is gone or it is over 6 hours old.

`VACUUM INTO` is synchronous and takes as long as reading the whole database. The **scheduled** worker therefore runs `src/scripts/snapshot.ts scheduled` in a child process, at lower priority, so chat and voice signalling do not stop meanwhile; it needs roughly 100 MB of memory while it runs. Two scheduled snapshots never overlap, a child that takes over 6 hours is ended, and one still running at shutdown is stopped with the server. The **pre-migration** snapshot stays in the server process on purpose: nothing may run before it is finished.

### Pre-migration snapshot: gated and fail-closed

The pre-migration snapshot is deliberately conservative:

- **Gated on a pending migration.** `initDatabase` snapshots only when **(a)** the DB file already existed before this boot (captured *before* opening the handle, since opening creates the file — a post-open check would snapshot an empty 0-row DB on first boot) **and (b)** `runMigrations` (`db/migrationRunner.ts`) finds something pending. Its `readMigrationState` matches the hash and timestamp of each row in `__drizzle_migrations` against the generated migrations; a missing table (pre-drizzle / empty DB) means all are pending, and an unknown, duplicate or missing interior entry stops the boot. Because schema history is stable across most restarts, this avoids churning the pre-migration retention with identical copies on every reboot.
- **Boot passes that rewrite rows take it too.** After migrating, `initDatabase` runs passes that repair stored data: the 1-on-1 DM key backfill (dm-system.md) and the stored permission normalisation (permissions.md, "Stored form"). Each calls `snapshotBefore` only when it is about to change a row, before the first write, so a clean database gets no snapshot; one snapshot per boot covers the migration and every pass.
- **Fail-closed: a snapshot failure aborts startup by design.** If the snapshot throws (e.g. **disk full**), `initDatabase` logs and **re-throws — the migration does not run and the server does not start.** The box stays on the *old* code with its data intact until the operator frees space and restarts. **Veyvox never migrates the schema without first securing a backup.** This is intentional: a failed-but-applied migration on an unbacked-up DB is the one unrecoverable scenario, so we refuse to enter it.

`BACKUP_DISABLED=true` turns off both the pre-migration snapshot **and** the scheduled worker (the gate at the top of `initDatabase` and the early return in `startBackupWorker`). Use it only when an external backup system owns `data/`.

### WAL checkpoint on shutdown

On `SIGINT`/`SIGTERM` the server calls `closeDatabase()` (`index.ts` shutdown handler), which checkpoints the WAL so the on-disk `backspace.db` is a complete, self-contained file. This keeps host-side copies of `data/backspace.db` consistent even without going through `VACUUM INTO` (e.g. an off-box host backup of the whole `data/` directory taken while the container is stopped).

### Configuration

All vars are parsed in `packages/server/src/config.ts` under `config.backup`. Defaults shown.

| Var | Default | Meaning |
|-----|---------|---------|
| `BACKUP_DIR` | `<dir(DB_PATH)>/backups` (i.e. `data/backups`) | Where snapshots are written. |
| `BACKUP_INTERVAL_HOURS` | `24` | Scheduled-snapshot cadence. |
| `BACKUP_KEEP_SCHEDULED` | `7` | Scheduled snapshots retained (newest-first). |
| `BACKUP_KEEP_PREMIGRATION` | `5` | Pre-migration snapshots retained. |
| `BACKUP_KEEP_MANUAL` | `10` | Manual snapshots retained. |
| `BACKUP_OFFSITE_CMD` | _(unset)_ | Off-box replication hook (see below). |
| `BACKUP_DISABLED` | `false` | Disable all automatic snapshots. |

### Retention / pruning

`pruneSnapshots()` enforces per-reason retention independently: it lists each reason's snapshots newest-first and unlinks everything past the keep count for that reason. Pruning runs after each **scheduled** and **manual** snapshot. (The pre-migration trigger does not prune inline — its own retention is enforced the next time a scheduled/manual snapshot prunes, and migrations are infrequent.) A failed prune is logged but never fatal.

### Off-box replication hook

After writing a snapshot, the server (or `./backup.sh`) invokes `BACKUP_OFFSITE_CMD` (if set). It only ever receives a complete, checked file. The command is run as `sh -c '<cmd> "$1"'` with the new snapshot's absolute path passed as `$1`, so the snapshot path is **always appended** as a trailing argument. A command that needs the path elsewhere references `"$1"` itself and ends with `&& :`, so that the appended copy goes to the no-op `:`. It runs inside the `backspace` container, whose image ships none of `rclone`, `aws` or `rsync`: use an image that adds the tool you call. This is **best-effort**: failures are logged, never fatal, and run asynchronously. Examples:

```bash
# The path comes last on its own:  <cmd> "<absolute snapshot path>"
BACKUP_OFFSITE_CMD='/app/data/push-snapshot.sh'

# The path comes before the destination: reference "$1" and end with "&& :"
BACKUP_OFFSITE_CMD='rclone copyto -- "$1" remote:backspace/$(basename "$1") && :'
BACKUP_OFFSITE_CMD='aws s3 cp "$1" s3://my-bucket/backspace/ && :'
BACKUP_OFFSITE_CMD='rsync -a -- "$1" backup-host:/srv/backspace-backups/ && :'
```

### Same-disk limitation (important)

Local snapshots live on the **same disk** as the live DB. They protect against:

- A bad migration (you can restore the pre-migration snapshot).
- Logical corruption or accidental data deletion.

They do **not** protect against **hardware loss** (disk failure, the box being destroyed). The snapshot dies with the disk that held the original.

> **To survive hardware loss you must replicate off the box.** Either set `BACKUP_OFFSITE_CMD` to push every snapshot to remote storage, **or** run a host-level backup of the `data/` directory (which also captures uploads, not just the DB). One of these is **required** for real durability; the built-in snapshots alone are not a disaster-recovery solution.

---

## 4. Restore

Restores are driven by `./restore.sh` from the host. Because `data/` (including `backspace.db` and `data/backups/`) is **container-owned (uid 1000)** via the bind-mount, the host user cannot rewrite those files directly — so the actual swap runs inside a throwaway root `alpine` container that mounts `data/`.

### List snapshots

```bash
./restore.sh
```

Lists every `*.db` in `data/backups/` newest-first with its size, and prints the restore command. (No arguments = list-and-exit; it never modifies anything.)

### Restore a snapshot

```bash
./restore.sh <snapshot-filename>
```

The argument is reduced to a basename — restore is always **from** `data/backups/`. The snapshot is first checked with `PRAGMA quick_check` in a one-off container of the app image, while the server keeps running: a damaged one is refused and nothing changes. If the check itself cannot run (for example, no image on this host), the script warns and leaves the decision to the confirmation. After a `y/N` confirmation, the script performs:

1. **`[1/3]` Stop the `backspace` container** (`docker compose stop backspace`) so nothing is writing to the DB.
2. **`[2/3]` Swap inside a root `alpine` container** (`docker run --rm -v ./data:/data alpine sh -c …`):
   - **Copy the snapshot** to `data/backspace.db.restoring`, next to the live database.
   - **Pre-restore copy** — if `data/backspace.db` exists, copy it to `data/backups/backspace-<ts>-pre-restore.db` so the pre-restore state is recoverable. A non-empty `backspace.db-wal` is kept with it as `…-pre-restore.db-wal`: after a crash or a forced stop, the newest messages are only there. **The two files belong together**; copy or delete them as a pair.
   - **Clear WAL/SHM** — `rm -f data/backspace.db-wal data/backspace.db-shm` so stale sidecar files don't corrupt the restored DB.
   - **Install** — rename `backspace.db.restoring` to `backspace.db`.
3. **`[3/3]` Start the container** (`docker compose start backspace`). On boot the server checkpoints/opens the restored DB and the healthcheck reports status (`docker compose logs -f backspace`).

Every step that can run out of space comes before the live files are touched, so a failed copy leaves the database as it was. The script then says so and leaves the container stopped; free space and run it again, or bring the server back with `docker compose start backspace`. The restore needs free space for one more copy of the snapshot and of the current database.

The pre-restore copy means a mistaken restore is itself undoable: run `./restore.sh` with the `*-pre-restore.db` name it printed. Its `-wal`, if there is one, is restored with it.

> The `pre-restore` reason tag is **not** in the auto-pruned reason set (`pre-migration` / `scheduled` / `manual`), so pre-restore copies are retained until manually cleaned up. Periodically prune old `*-pre-restore.db` files (with their `-wal`) by hand if disk is tight.

### Restoring an older snapshot into a newer build

A snapshot only carries the schema of the build that wrote it. On boot `initDatabase()` re-runs `migrate()`, so a snapshot taken before a migration is brought forward automatically and the restore itself works. What a restore always costs is the **data** written between the snapshot and now.

The standalone upgrade uses the same generated-history runner and snapshot
boundary for old backups. It preserves native accounts/content and refuses
ambiguous dependencies before mutation; do not reset the database, delete uploads
or hand-edit migration history to bypass a refusal. Preserve the snapshot and
review the reported category using [database.md](database.md).

---

## 5. Image Pinning & Upgrades

The third-party images are **pinned to explicit tags** in `docker-compose.yml`, never `latest`:

| Service | Pinned image |
|---------|--------------|
| `caddy` | `caddy:2.11.9-alpine` |
| `livekit` | `livekit/livekit-server:v1.9.11` |

Pinning makes deploys reproducible — a rebuild pulls the exact same proxy/SFU version every time, so an upstream release can't silently change behavior under you.

The `backspace` image itself defaults to `ghcr.io/bernardokcosta/backspace:latest` (`BACKSPACE_IMAGE` / `BACKSPACE_IMAGE_TAG`). `latest` is chosen for a frictionless first install, but it is a **moving** tag: operators who want reproducible upgrades should pin `BACKSPACE_IMAGE_TAG` to a released version (e.g. `1.0.0`) in `.env` and bump it deliberately. On the source-build paths (`deploy.sh`, `install.sh`'s fallback) the image is built from the `Dockerfile`, which pins the `node:24-slim` base by digest.

**Upgrade procedure:** bump the tag in `docker-compose.yml` → test the new version (locally or on one box) → redeploy. Concretely:

1. Edit the image tag in `docker-compose.yml` (e.g. `caddy:2.11.9-alpine` → `caddy:2.12.0-alpine`).
2. Deploy to **one** box first (`./deploy.sh vm`) and verify `/api/health` is healthy and (for LiveKit) that voice still connects.
3. Once verified, roll it to the other box (`./deploy.sh pi`, or `./deploy.sh all` going forward).

Never pin to a floating tag like `latest` or a bare major — it defeats reproducibility and turns every rebuild into an uncontrolled upgrade.

---

## 6. Metrics

Optional [Prometheus](https://prometheus.io/) metrics, **off by default** (`packages/server/src/utils/metrics.ts`). No external service is needed to run the server, and with metrics off nothing is collected.

| Var | Default | Meaning |
|-----|---------|---------|
| `METRICS_PORT` | _(unset: off)_ | Port of the metrics listener. Must differ from `PORT`. |
| `METRICS_HOST` | `127.0.0.1` | Address it listens on. |
| `METRICS_TOKEN` | _(unset)_ | When set, every request needs `Authorization: Bearer <token>`. |

- **It has its own listener** and serves only `GET /metrics`. It is never a route of the app port, so Caddy or your own proxy cannot expose it by accident. Do not publish the port in Compose.
- **Unsafe settings refuse to boot.** Any `METRICS_HOST` other than `localhost`, `127.x.x.x` or `::1` needs a `METRICS_TOKEN` of at least 32 characters (`openssl rand -hex 32`). A port that is already taken is different: it is logged, metrics stay off, and the server runs.
- **In Docker, loopback means inside the container.** To look once: `docker exec backspace node -e "fetch('http://127.0.0.1:9464/metrics').then(r => r.text()).then(console.log)"`. For a Prometheus container on the same Compose network, set `METRICS_HOST=0.0.0.0` and a token, and scrape `backspace:9464`:

```yaml
scrape_configs:
  - job_name: veyvox
    authorization:
      credentials: <METRICS_TOKEN>
    static_configs:
      - targets: ['backspace:9464']
```

| Metric | Type | Meaning |
|---|---|---|
| `veyvox_build_info{version}` | gauge | Always 1; the label is the running version. |
| `veyvox_ws_connections`, `veyvox_ws_connected_users` | gauge | Authenticated sockets, and the accounts behind them. |
| `veyvox_ws_events_total{type}` | counter | Messages received on them. Unknown types count as `other`. |
| `veyvox_http_request_duration_seconds{method,route,status}` | histogram | By route template (`/api/channels/:id/messages`) and status class (`2xx`). Web files share `static`, 404s `unmatched`; WebSocket sessions are left out. |
| `veyvox_event_loop_delay_seconds{quantile}` | gauge | Since the previous scrape, so use one scraper. An idle server reads about the 20 ms sampling interval, or 30 ms on Windows. |
| `veyvox_game_plugin_starts_total`, `veyvox_game_plugin_crashes_total` | counter | Game plugin starts, and unexpected stops. |
| `process_cpu_seconds_total`, `process_resident_memory_bytes`, `process_start_time_seconds` | | The server process. |
| `veyvox_heap_used_bytes`, `veyvox_external_memory_bytes` | gauge | JavaScript heap, and native memory such as buffers. |
| `veyvox_db_size_bytes`, `veyvox_db_wal_size_bytes` | gauge | Database and WAL files. |
| `veyvox_backup_last_success_timestamp_seconds{reason}`, `veyvox_backup_last_size_bytes{reason}` | gauge | Newest snapshot on disk, manual ones included. **Worth an alert** when `scheduled` gets older than the interval. |
| `veyvox_backup_scheduled_total{result}`, `veyvox_backup_scheduled_duration_seconds` | | Scheduled snapshots since the start. |

Every label comes from a fixed list. No metric carries a user, space or channel, a name, an address or a URL; keep it that way when adding one.

To measure the limits of a machine, see [`scripts/load/README.md`](../../scripts/load/README.md).

---

## 7. Known Limitations (out of scope)

These are accepted constraints of the current deploy model, documented so operators aren't surprised:

- **`deploy.sh` still builds on each target host.** The public `install.sh` path now defaults to the prebuilt GHCR image (multi-arch, so a Pi pulls a native image), but `deploy.sh` — Heidi's rsync-then-`up -d --build` helper — deliberately builds from the rsynced working tree on the box (it caps the build cache and prunes old images to compensate). A native-module or toolchain regression can still surface on ARM but not x86, or vice-versa, on that path; the CI multi-arch build catches most such regressions before release.
- **A deploy causes brief downtime + WebSocket reconnect.** `docker compose up -d --build` rebuilds and recreates the `backspace` container; while it restarts, the server is briefly unavailable and every connected client's WebSocket drops and must reconnect. There is no rolling/zero-downtime deploy. Clients reconnect automatically, but in-flight requests during the swap can fail.
- **Open clients switch to a new web build within about a minute of the deploy, by reloading.** A client in a voice channel or DM call (including one still ringing) keeps running the old build until the call ends, then reloads onto the new one. While any tab in a browser has a call, the other tabs of that browser wait with it. The web and desktop clients behave the same way.
- **A custom public port belongs in `DOMAIN`.** Native operation supports it in proxy mode; URLs preserve the scheme, host and explicit port. There is no cross-server identity/peering configuration.
- **`deploy.sh all` can mask one host failing.** The `all` target runs both deploys in parallel (`deploy … & deploy … & wait`). The visible "Deployment complete." is printed regardless of whether one host's build failed mid-stream; the failure scrolls by in the interleaved output. After an `all` deploy, **confirm `/api/health` on both boxes** rather than trusting the final line. For a high-stakes change, deploy to one box at a time.

---

## 8. Quick Operator Reference

| Task | Command |
|------|---------|
| First-time install | `./install.sh` (or `DOMAIN=chat.example.com DEPLOY_MODE=proxy ./install.sh`) |
| Update (snapshot, health check, rollback) | `./update.sh` |
| Update by hand (prebuilt image) | `git pull && docker compose pull && docker compose up -d` |
| Update by hand (from source / fork) | `git pull && docker compose up -d --build` |
| Redeploy both boxes | `./deploy.sh all` |
| Redeploy one box | `./deploy.sh pi` / `./deploy.sh vm` |
| Bring stack up manually | `docker compose up -d` (proxy/tunnel: `.env`'s `COMPOSE_FILE` auto-adds the overlay) |
| Check health | `curl -fsS https://<domain>/api/health` |
| Take a manual snapshot | `./backup.sh` |
| List snapshots | `./restore.sh` |
| Restore a snapshot | `./restore.sh <snapshot-filename>` |
| Rotate legacy seed admin | `docker exec -w /app/packages/server backspace node --import tsx/esm src/scripts/remediate-seed-admin.ts` |
| Grant first admin (fresh instance) | Register the first account; it becomes admin automatically. |
