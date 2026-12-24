# Games Platform (Voice Channel Plugins)

Source files:
- `packages/shared/src/gamePluginApi.ts` — The contract for game authors in one file without imports: manifest, permissions, host API, plugin interface. Copy it into a game
- `packages/shared/src/games.ts` — Other shared types, `GAME_ID_PATTERN`, `GAME_BRIDGE_PROTOCOL_VERSION`, `GAME_MAX_BUNDLE_BYTES`, `validateGameManifest()`, `compareSemver()`
- `packages/server/src/games/pluginTypes.ts` — `GamePluginError`; re-exports the contract types
- `packages/server/src/games/bundleInstaller.ts` — SSRF-checked manifest fetch (`ETag`), `.tar.gz` download, SHA-256 verification, safe extraction
- `packages/server/src/games/pluginRunner.ts` — `PluginRunner`, the only way the manager talks to a running version; the `inline` implementation
- `packages/server/src/games/pluginProcess.ts` — the `process` implementation: spawn, calls, limits, host API on the server side
- `packages/server/src/games/pluginChild.ts` — entry point of a plugin process: host API on the plugin side, lock-down
- `packages/server/src/games/manifestSignature.ts` — Ed25519 check of a manifest
- `packages/server/src/games/gamePluginManager.ts` — Plugin lifecycle, multi-version room affinity & draining, 1 s tick loop, 6 h auto-update scheduler, fail-soft default seeding
- `packages/server/src/games/gameProgression.ts` — Atomic `settleGameRound()`, `readGameRanking()`, `getSanitizedSpaceProfiles()`
- `packages/server/src/routes/games.ts` — Instance admin, space admin, voice channel room, ranking, and versioned asset routes
- `packages/server/src/utils/csp.ts` — `buildGameAssetCsp(origin)` and `frame-src 'self'`
- `packages/web/src/components/games/VeyvoxGameBridge.ts` — `postMessage` v1 controller, authenticated API proxy, scoped storage, `AudioManager` SFX/music proxy
- `packages/web/src/components/games/GameIframeHost.tsx` — Sandboxed `<iframe>` host and bridge lifecycle
- `packages/web/src/components/games/GamesPicker.tsx` — Available games picker with existing-room join or new-room creation
- `packages/web/src/components/games/GameSession.tsx`, `GameTile.tsx`, `GameStage.tsx` — Multi-room voice mosaic tiles and focused stage
- `packages/web/src/components/ui/ProfileVoiceGame.tsx`, `packages/web/src/utils/joinVoiceGame.ts` — the game room a profile's user is in, and the way into it
- `packages/web/src/components/modals/instanceSettingsPanels/GamesPanel.tsx` — Instance Settings → Games admin panel
- `packages/web/src/components/modals/spaceSettingsPanels/SpaceGamesPanel.tsx` — Space Settings → Games enable/disable panel

Cross-references: [database.md](database.md), [api.md](api.md), [websocket.md](websocket.md), [admin.md](admin.md), [spaces.md](spaces.md), [web-security.md](web-security.md).

---

## 1. Overview & Two-Tier Governance

Veyvox hosts voice-channel games as **runtime dual-bundle plugins** installed from public `manifest.json` URLs (e.g., GitHub releases). Each plugin ships a precompiled Node ESM backend (`server.mjs`) and a static web frontend (`web/`), requiring no build toolchain in production containers and no server restart to install, update, or remove.

Governance is split across two administrative tiers:

| Tier | Who | Surface | Capabilities |
|------|-----|---------|--------------|
| **Instance** | Instance admin (`users.isAdmin = 1`) | Instance Settings → **Games** (`GamesPanel`) | Add a game by `manifest.json` URL, toggle `autoUpdate` / `enabledByDefault`, turn a game off for the whole instance (`disabled`), trigger manual update, roll back to the previous version, remove installed games. Only instance admins can trust and load third-party server code. |
| **Space** | Space manager (`MANAGE_SPACE`) | Space Settings → **Games** (`SpaceGamesPanel`) | Enable or disable games already installed on the instance for that space. Cannot install arbitrary URLs. |

Space enablement resolution: if a row exists in `space_enabled_games` for `(spaceId, gameId)`, its `enabled` flag wins; otherwise the space inherits `installed_games.enabled_by_default`. A game with `installed_games.disabled = 1` wins over both: spaces do not see it, its rooms end, and auto-update skips it.

---

## 2. `manifest.json` Contract & Bundle Verification

`validateGameManifest()` (`packages/shared/src/games.ts`) enforces **schema v1**:

```json
{
  "schemaVersion": 1,
  "apiVersion": 1,
  "permissions": ["voice.presence", "profiles.read", "ranking.write"],
  "id": "juno",
  "name": "Juno",
  "version": "1.0.0",
  "description": "Card game for voice channels (2-6 players).",
  "author": "bernardokcosta",
  "license": "AGPL-3.0-only",
  "homepage": "https://github.com/bernardokcosta/Juno",
  "minPlayers": 2,
  "maxPlayers": 6,
  "capabilities": { "ranking": true, "bots": true },
  "bundle": {
    "url": "https://github.com/bernardokcosta/Juno/releases/download/v1.0.0/juno-plugin-1.0.0.tar.gz",
    "sha256": "<64-char-hex>",
    "sizeBytes": 12345678
  },
  "entry": {
    "server": "server.mjs",
    "client": "web/index.html",
    "icon": "web/icon.webp",
    "cover": "web/cover.webp"
  }
}
```

Validation and installation rules (`bundleInstaller.ts`):
- **`id`**: matches `^[a-z0-9][a-z0-9-]{1,31}$`. Unique per instance; installing a second manifest URL with an already-taken `id` is rejected.
- **`version`**: strict SemVer (`compareSemver`). Updates require a strictly greater version.
- **`apiVersion`** (optional, default 1): the host API version the server entry is written for. A version this server does not offer is refused, and an installed game keeps running what it has. Version 1 only grows by optional members; a change that would break a published game gets a new number, and the old one stays accepted for at least one minor release after the new one appears.
- **`permissions`** (optional): see 2.1. An unknown entry is refused.
- **SSRF boundary**: both `manifestUrl` and `bundle.url` go through Veyvox's outbound URL guard (`https:` only in production; `http://127.0.0.1` / `localhost` permitted only when `NODE_ENV !== 'production'`).
- **Bundle integrity & extraction**: `.tar.gz` download is size-bounded (`GAME_MAX_BUNDLE_BYTES` = 100 MiB uncompressed), must be exactly `bundle.sizeBytes` long, is verified against `bundle.sha256` before extraction, and extracted to `data/games/<gameId>/<version>/` with tar-slip (`..`, absolute paths, drive letters) and symlink rejection.
- **Entry paths**: `entry.server`, `entry.client`, `entry.icon`, `entry.cover` must be safe relative paths (no leading slash, backslashes, null bytes, or `.` / `..` segments).

### 2.1. Permissions

| Permission | Host call |
|---|---|
| `voice.presence` | `isUserInVoice` |
| `profiles.read` | `getProfiles` |
| `ranking.read` | `progression.readRanking` |
| `ranking.write` | `progression.settleRound` |

`gameId`, `version`, `getChannelSpaceId`, `notifyChannel` and `log` need none. The server checks every call on its own side, in both isolation modes; an undeclared one throws in the plugin and is logged. A manifest without `permissions` predates them and asks for all four, which is what games installed before this existed are recorded with.

Installing is two steps: `POST /api/admin/games/preview` shows what the manifest asks for, and `POST /api/admin/games` with the returned `manifestHash` installs that manifest and no other. An update that asks for more than `installed_games.approved_permissions_json` is not downloaded: it is stored in `pending_update_json`, the running version stays, and an admin approves it by sending the shown permissions with `POST /api/admin/games/:gameId/update`. If the manifest asks for yet more by then, it waits again. Asking for less needs no approval, and asking again later does. Rooms still open on an older version keep that version's permissions.

### 2.2. Signature

`bundle.sha256` comes from the same manifest as the URL, so it proves that the download is intact, not who made it. A publisher can add a signature:

```json
"signature": { "publicKey": "<base64 SPKI DER>", "value": "<base64>" }
```

It is an Ed25519 signature over the UTF-8 text `<id>\n<version>\n<bundle.sha256 in lower case>`. In Node:

```js
const { privateKey, publicKey } = crypto.generateKeyPairSync('ed25519'); // once; keep the private key off the release server
const value = crypto.sign(null, Buffer.from(`${id}\n${version}\n${sha256}`), privateKey).toString('base64');
const key = publicKey.export({ format: 'der', type: 'spki' }).toString('base64');
```

A signature that does not hold is always refused. An unsigned game can be installed; the dialog says so. The key of the first signed version a server installs is pinned in `installed_games.signing_key`, and from then on an update that is unsigned or signed with another key is refused and recorded in `last_error`. This guards updates against a stolen release account, not the first installation. There is no key rotation: a publisher who lost the key has to ask admins to remove the game and install it again (rankings are kept). `permissions` and `apiVersion` are not signed; widening them needs an admin's approval anyway.

---

## 3. Server Runtime (`GamePluginManager` & `VeyvoxGameServerPlugin`)

### 3.1. Plugin Contract

Each plugin's `entry.server` ESM module exports a factory `createGamePlugin(host: GameHostContext): VeyvoxGameServerPlugin`:

- **`GameHostContext`** (scoped to `(gameId, version)` — never exposes raw DB handles, JWT secrets, or other games' data):
  - `getChannelSpaceId(channelId): string | null`
  - `isUserInVoice(channelId, userId): boolean`
  - `notifyChannel(channelId, roomId, roomListChanged?)` — emits WS `game_updated` via `sendToChannel` (`VIEW_CHANNEL`-filtered)
  - `getProfiles(spaceId, userIds): Record<string, SanitizedGameProfile>` — current sanitized user/nickname profiles
  - `progression.settleRound(input)` — atomic, idempotent round settlement scoped to `host.gameId`
  - `progression.readRanking(spaceId, viewerUserId, { limit, offset })` — paginated space ranking + `me`
  - `log` — game-scoped logger (`info`, `warn`, `error`)
- **`VeyvoxGameServerPlugin`**:
  - `createRoom(channelId, userId, body, query)` → `{ roomId, result }`
  - `getState(roomId, channelId, userId, query)` → private player/spectator snapshot
  - `handleCommand(roomId, channelId, userId, body, query)` → command result
  - `listRooms(channelId)` → `GameRoomSummary[]` (`roomId`, `gameId`, `version`, `phase`, `playerCount`, `maxPlayers`, `hostId`, `hostName`)
  - `hasActiveRooms?()` → used for version draining
  - `tick()` → invoked every 1 second while the version is running, never while the previous one has not returned
  - `dispose()` → cleanup on unload, drain completion, or server shutdown

*Trust boundary:* `server.mjs` executes code on the server's machine, which is why only instance admins can register manifest URLs and the admin UI displays a trust warning. Its own process (3.3) limits what a mistake can break; it is not a sandbox for hostile code.

### 3.2. Lifecycle, Fail-Soft Seeding, Auto-Update & Multi-Version Draining

- **Persistent storage:** `GAMES_DATA_DIR` (defaults to `<dirname(DB_PATH)>/games`, i.e., `/app/data/games` in Docker).
- **Default game seeding (Juno & Jolf):** `instance_settings.default_games_seeded` stores a per-game bitmask (`1` = Juno, `2` = Jolf). On boot, for each default game whose bit is unset and whose manifest URL (`DEFAULT_JUNO_MANIFEST_URL`, `DEFAULT_JOLF_MANIFEST_URL`) is non-empty, `GamePluginManager` sets its bit and asynchronously installs it if neither its `id` nor its `manifestUrl` already exists in `installed_games`. Existing instances upgrading from pre-Jolf versions (`default_games_seeded = 1`) seed Jolf without re-seeding a removed Juno, and instances that already installed Jolf manually are left untouched. Seeding is **fail-soft**: offline boots still start cleanly and record `status = 'error'` + `last_error` for later retry (never overwriting an existing `installed` row). Because each game's bit stays set, explicitly removing a default game prevents automatic re-installation on subsequent boots.
- **Auto-update scheduler:** runs periodically (`GAMES_AUTO_UPDATE_INTERVAL_MS`, default 6 hours) for installed games with `auto_update = 1`, sending `If-None-Match` (`manifest_etag`) to avoid redundant transfers.
- **Multi-version draining:** when a newer version is installed or auto-updated, the new bundle is downloaded, SHA-256 verified, extracted, and started once as a check before `activeVersion` switches to it. New rooms are created on `activeVersion`. Existing rooms remain pinned via `roomAffinities` to their original version (and continue fetching their pinned frontend assets at `/api/games/:gameId/v/:version/assets/*`) until the last room on the old version ends, at which point `GamePluginManager` calls `dispose()` on the old plugin instance. The version that was just replaced stays on disk as `previous_version`; anything older is removed. Directories left by a server stopped mid-drain are removed at the next boot. If an update fails at download, verification, or load time, the active version continues running undisturbed and `last_error` is recorded.
- **Rollback:** `POST /api/admin/games/:gameId/rollback` makes `previous_version` active again. Rooms open on the version left behind finish there. It turns `auto_update` off, or the next check would install the same version again; a manual update still can. Only one step back exists.
- **Turning a game off:** `PATCH /api/admin/games/:gameId {disabled: true}` stops its code, ends its rooms (clients get `game_updated` with `roomListChanged`) and keeps its files, settings and rankings. Turning it on again also clears an `error` status caused by crashes.
- **Lazy start:** boot only checks that the files are there. A version starts with the first room created on it, and once at install or update, so a broken bundle is refused before it becomes active.
- **Removal:** `DELETE /api/admin/games/:gameId` disposes all loaded versions, removes `data/games/<gameId>/`, deletes the `installed_games` row (cascading `space_enabled_games`), and broadcasts `space_games_updated` to all spaces. Historical `game_player_stats` / `game_round_*` rows are preserved.

### 3.3. Process Isolation

`GAMES_PLUGIN_ISOLATION=process` (default) gives every running version its own Node process. `inline` imports it into the server, as earlier versions did, and is only an escape hatch: it has none of what follows.

**Lifetime.** The process starts with the first room (or for a moment at install and update, to try the bundle) and stops 60 seconds after the last room closed. State a plugin keeps outside rooms is lost then. A server without open rooms runs no plugin process. The process ends when its pipes close, so it does not outlive a killed server; shutdown asks for `dispose()` and kills after one second.

**Channels.** Requests go to the child's stdin and are read asynchronously. The host API returns values, not promises, and published games rely on that, so a host call writes to fd 3 and then blocks reading fd 4. Whether those pipes block is up to the platform: reads and writes treat `EAGAIN` as "wait and try again". Messages are length-prefixed JSON of at most 4 MiB, so arguments and results must be JSON values. `notifyChannel` and `log` do not wait for an answer.

**What the plugin gets.** `NODE_ENV` and `TZ` as its whole environment (Windows adds its fixed system variables), read access to its own directory, a V8 heap of `GAMES_PLUGIN_MEMORY_MB`, and the builtins that only compute (`crypto`, `events`, `util`, `zlib`, ...). Importing `fs`, `child_process`, `worker_threads`, `net`, `http` and the like fails, `fetch` and `WebSocket` are absent, and Node's permission model denies files, processes, threads and native addons underneath. Console output is discarded; use `host.log`.

**Limits and recovery.** A call without an answer for 5 seconds, a resident size above the heap limit plus 160 MiB, an invalid message, or an error thrown outside a call ends the process. An error thrown inside a call only fails that call, as before. After a crash the version's rooms are gone (`game_updated` with `roomListChanged: true`), requests that were waiting get `503 game_crashed`, and a new room may start it again after 1 second, then 4. The third crash within 10 minutes sets `status = 'error'` with the reason in `last_error`. An admin can roll back, update, or turn the game off and on. `gamePluginStats` (`gamePluginManager.ts`) counts starts and crashes.

**What it is not.** Node's documentation says the permission model does not protect against malicious code, and the lock-down in `pluginChild.ts` removes tools rather than proving there are none left. The child runs as the same system user as the server. Treat a plugin as code you trust.

**Alternatives not taken.** `worker_threads` share the process, so an exhausted heap or `process.exit` still reaches the server. `isolated-vm` is a native addon for every platform and would break the plugins' use of Node globals. Containers per plugin would need a Docker socket.

---

## 4. Frontend Isolation & `VeyvoxGameBridge`

### 4.1. Opaque-Origin Sandbox & Explicit-Origin Asset CSP

Game frontends render inside `<iframe src="/api/games/<gameId>/v/<version>/assets/index.html?r=<roomId>" sandbox="allow-scripts" />` — deliberately **without** `allow-same-origin`. The asset route serves the bundle's `web/` directory, so the page is always `web/index.html`; `entry.client` is only checked to exist at install. The iframe runs in an opaque `null` origin and cannot read the host's `localStorage`, cookies, DOM, or JWT.

Because `'self'` does not match the server origin inside an opaque-origin iframe, `GET /api/games/:gameId/v/:version/assets/*` emits a dedicated enforcing CSP via `buildGameAssetCsp(origin)` (see [web-security.md](web-security.md#4-route-level-override)):
- `script-src`, `style-src`, `img-src`, `media-src`, `font-src`, `base-uri` allow the server's explicit request origin (`http(s)://host[:port]`)
- `connect-src 'none'` forces all network API calls through the `postMessage` bridge
- `frame-ancestors 'self'` and `X-Frame-Options: SAMEORIGIN` restrict framing to the Veyvox app
- Versioned assets are served with `Cache-Control: public, max-age=31536000, immutable`; HTML files with `no-cache`

### 4.2. `postMessage` v1 Protocol (`VeyvoxGameBridge`)

`VeyvoxGameBridge` validates `event.source === iframe.contentWindow` on every incoming message and posts responses to the iframe (`protocolVersion: 1`):

| Direction | Message `type` | Purpose |
|-----------|----------------|---------|
| Game → Host | `game:ready` | Signals iframe mount; host replies with `host:init` (`gameId`, `version`, `roomId`, `channelId`, `spaceId`, sanitized `user`, `locale`, `reducedMotion`, `audio`, `focused`, `capabilities`). |
| Game → Host | `game:api_request` | Proxies `{ requestId, endpoint: 'state' \| 'command' \| 'ranking', method, query, body }` through Veyvox's authenticated `api.games.*` client and replies with `host:api_response`. The game never sees the JWT. |
| Game → Host | `game:storage_get` / `game:storage_set` | Scoped preference persistence under `veyvox-game-pref:<gameId>:<key>` (max key 128 chars, max value 32 KiB UTF-8). For `gameId === 'juno'`, transparently migrates legacy `backspace-juno-preferences` on first read. |
| Game → Host | `game:audio_play_sfx`, `game:audio_music_play`, `game:audio_music_pause`, `game:audio_music_volume` | Proxies audio through `AudioManager`'s master output bus so `outputDeviceId`, limiter, deafen, global SFX volume, and focus-based music pausing work identically to native UI. `assetPath` is strictly validated as a relative path ending in `.ogg`, `.mp3`, `.wav`, or `.webm` under `/api/games/<gameId>/v/<version>/assets/`. |
| Game → Host | `game:leave_room`, `game:minimize` | Leaves the game room (unmounting the iframe and stopping audio) or returns to the voice mosaic while keeping the room session mounted. |
| Host → Game | `host:ws_invalidated` | Relays WS `game_updated` events for the active room. |
| Host → Game | `host:audio_changed`, `host:focus_changed`, `host:locale_changed` | Pushes live deafen/SFX-volume, focus/visibility, and locale changes; host also pauses/resumes proxied music automatically on focus loss or deafen. |

---

## 5. Multi-Room Voice Mosaic UX

Multiple rooms — of the same game or different games — can coexist in a single voice channel:

- **`GamesPicker`**: lists enabled games for the current space (`GET /api/spaces/:spaceId/games/available`) with cover/icon art, description, and player range. Selecting a game that already has active rooms in the voice channel offers **Join existing room** (showing active rooms with player counts and phase) or **Create new room**; otherwise it creates and enters a room directly.
- **Explicit "Join game room" opt-in (`GameTile` / `GameStage` / `GameSession`)**: active rooms appear in the voice mosaic as cards with a **"Join game room"** action (mirroring the screen-share watch flow). Voice participants do **not** mount the game `<iframe>` or hear any game audio until they explicitly join a room. Once joined, minimizing returns to the mosaic while keeping the iframe mounted so turn alerts and SFX continue until the user leaves the room or disconnects from voice.

### 5.1. Who Is in a Game

People outside the call see who is in a game room, the way they see who is sharing a screen.

- **Source.** Only the client knows which room it has open, so it reports it as `game: { gameId, roomId }` on `voice_status` (`broadcastVoiceStatus()`), and `GameSession` sends that again whenever the joined room changes. Spectators and minimized rooms count: "in the game" means the room is open, not that the user holds a seat.
- **What the server passes on.** `ConnectionManager.setVoiceGame` keeps the report only when `GamePluginManager.findRoom` finds that room open in the sender's voice channel, and adds the installed game's `name`. Viewers get it as `game` in `voice_status_update` and in `voiceUserStates` (`ready`, `space_voice_state`), with the same `VIEW_CHANNEL` filter as the other voice flags. It is held in memory, and counts only while the user sits in the channel it was reported for.
- **When it ends.** Leaving the room, the call or the channel removes it. When a room closes (it ended, its version crashed, the game was turned off or removed) the manager calls `onRoomClosed`, and the server clears it for everyone who was there, without waiting for their clients.
- **Where it shows.** A controller badge in the voice user row (channel sidebar, mobile channel list, mobile join sheet), beside the mute, deafen and LIVE marks, labelled `voice:badges.inGame` with the game's name.
- **Joining from a profile.** `ProfileVoiceGame` (profile card and full profile) offers **Join game room**, or **Return to game** when this client is already in that room; never on the user's own profile, and disabled without `CONNECT` on the channel. It joins the voice channel if needed. `gameStore.requestRoom` then waits for the voice connection and the channel's room list, because a room is readable only from a seat in the call. A room that ended meanwhile gives the `game_room_not_found` text; going to another channel drops the request. A full or running room opens as it does from its tile, and the game decides what a newcomer may do.

---

## 6. Generic Progression & Ranking

Tables added by migration `0057_games_platform.sql` (see [database.md](database.md#games-platform-0057)):
- `game_round_results`: PK `(game_id, round_id)`
- `game_round_participants`: PK `(game_id, round_id, user_id)`, optional `place` (`>= 1`), `team`, `score`, `xp` (`>= 0`), `outcome` (`completed | abandoned | unranked`)
- `game_player_stats`: PK `(game_id, space_id, user_id)`, `total_xp`, `wins`, `completed_rounds`

**Trust model:** each game's `server.mjs` computes standings and XP awards; `host.progression.settleRound()` validates generic invariants (idempotent `roundId`, non-negative integer `xp`, `place >= 1`, real non-bot/non-deleted space members, valid `outcome`) and commits results, participants, and stat increments in a single atomic transaction.

**Migration & account deletion:**
- `0057_games_platform.sql` copies all historical `juno_round_results`, `juno_round_participants` (`card_count` → `score`), and `juno_player_stats` rows into `game_*` with `game_id = 'juno'`; `0058_drop_legacy_juno_tables.sql` then drops the `juno_*` tables.
- `tombstoneUser()` deletes a tombstoned account's rows from `game_round_participants` and `game_player_stats` across all `game_id`s.
