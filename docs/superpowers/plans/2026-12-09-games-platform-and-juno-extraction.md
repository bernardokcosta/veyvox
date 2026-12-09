# Games Platform & Juno Extraction Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Transform Veyvox into a runtime-extensible voice-channel game plugin platform (with instance/space governance, auto-updates with multi-version draining, and explicit "Join game room" mosaic UX), extract Juno 100% into `github.com/bernardokcosta/Juno` as the default removable plugin with 100% gameplay/audio/XP parity, and ship a standalone P2P WebRTC version of Juno on GitHub Pages.

**Architecture:** Each game repository publishes a `manifest.json` referencing a prebuilt `.tar.gz` bundle containing an ESM backend entry (`server.mjs`) and static frontend (`web/`). Veyvox downloads and SHA-256-verifies bundles into `data/games/<gameId>/<version>/`, loads `server.mjs` dynamically into `GamePluginManager` with multi-version room affinity and automatic draining on update, and serves `web/` at `/api/games/:gameId/v/:version/assets/*` inside an opaque-origin `<iframe sandbox="allow-scripts">` communicating via a versioned `postMessage` bridge (`VeyvoxGameBridge`) that proxies authenticated API calls, scoped preferences, and `AudioManager` playback.

**Tech Stack:** TypeScript (strict, no `any`), Fastify 5, Drizzle ORM + better-sqlite3, React 19, Vite, Tailwind 3 (Aether Drift), Zustand 5, Vitest, Node 24 (`node:zlib`, `node:crypto`, dynamic `import()`), GitHub Actions, WebRTC P2P (`trystero` or `peerjs`, MIT/ISC) for GitHub Pages standalone mode.

**Spec:** `docs/superpowers/specs/2026-12-09-games-platform-and-juno-extraction-design.md`

## Global Constraints

- Strict TypeScript, zero `any`, complete implementations only (no TODOs or stubs).
- Build order in Veyvox is fixed: `shared` → `server` → `web` (`pnpm build`).
- Every user-facing string in Veyvox web goes through i18n catalogs (`pnpm check:i18n` must pass); server errors use `ErrorCode` (`sendError`).
- `pnpm lint` must exit 0 (`--max-warnings 0`); run `pnpm lint:prune` if fixing pre-existing suppressions.
- No strong-copyleft or non-permissive new dependencies in Veyvox; `bernardokcosta/Juno` uses `AGPL-3.0-only`.
- Database schema changes go through `packages/server/src/db/schema.ts` → `pnpm --filter @veyvox/server db:generate` (never hand-edit generated SQL unless writing an explicit data-migration step inside a new Drizzle migration).
- Design system "Aether Drift" (`docs/systems/design-system.md`): floating surfaces use `.glass*`, inputs use `.input-standard`/`.input-search`, primary accent `#7c6cf6`.
- Zero Juno-specific files, routes, tables, or assets remain in `bernardokcosta/veyvox` after Phase 2.
- 100% Juno parity inside Veyvox (all special cards, duos, stacking, bots, SFX/music via `AudioManager` with outputDeviceId/deafen/focus pause, migrated preferences, migrated XP/ranking, desktop + mobile).
- Runtime plugin install/update/remove must work inside Docker without build toolchains or server restarts.

## Review Focus

1. **Tar-slip / symlink / decompression bomb in bundle extraction:** A malicious or corrupted `.tar.gz` containing `../` paths, absolute paths, symlinks, or >100 MB decompressed payload must be rejected before writing any file into `data/games/` — tested in Task 3.
2. **Offline or unreachable default Juno manifest at boot:** If a Veyvox instance starts with no internet access on first boot, `defaultGamesSeeded` must not crash startup; the server boots cleanly, records `status: 'error'` with `lastError`, and allows retry via auto-update or manual Update — tested in Task 4.
3. **Multi-version draining while active rooms finish:** Updating a game from `1.0.0` to `1.1.0` while a room is mid-match must keep that room's `GET/POST` commands and `/v/1.0.0/assets/*` working until the room closes, route new rooms to `1.1.0`, and automatically dispose + delete `1.0.0` once drained — tested in Task 4 & Task 6.
4. **Opaque-origin iframe security & audio parity:** A game iframe must never access host `localStorage`/JWT, its CSP must emit the server's explicit origin so assets load without `allow-same-origin`, and audio `assetPath` requests must reject path traversal (`../`) before reaching `AudioManager` — tested in Task 6 & Task 7.
5. **Existing Juno XP & preference preservation on upgrade:** Upgrading a database with existing `juno_round_results`, `juno_round_participants` (`card_count`), and `juno_player_stats` must preserve every row under `gameId = 'juno'` (`score = card_count`), and `tombstoneUser()` must erase personal rows across all games; `backspace-juno-preferences` in browser `localStorage` must migrate on first read — tested in Task 2, Task 5 & Task 7.

---

## Phase 1 — Veyvox Game Plugin Platform

### Task 1: Shared Game Platform Contracts & Error Codes

**Files:**
- Create: `packages/shared/src/games.ts`
- Modify: `packages/shared/src/errors.ts`
- Modify: `packages/shared/src/index.ts` (if barrel exports exist)
- Test: `packages/shared/src/games.test.ts`

**Interfaces:**
- Consumes: `ErrorCode` registry in `packages/shared/src/errors.ts`
- Produces:
  - `GameManifest` (schemaVersion 1, id, name, version, description, author, license, homepage, minPlayers, maxPlayers, capabilities, bundle `{ url, sha256, sizeBytes }`, entry `{ server, client, icon, cover }`)
  - `InstalledGameInfo`, `SpaceGameInfo`, `AvailableGameInfo`, `GameRoomSummary`
  - `GameRankingEntry`, `GameRankingPage`, `GameRoundSettlementInput`, `GameRoundParticipantInput`
  - `VeyvoxGameBridgeHostMessage`, `VeyvoxGameBridgeClientMessage`, `GAME_BRIDGE_PROTOCOL_VERSION = 1`
  - `GAME_ID_PATTERN`, `validateGameManifest(raw: unknown): { ok: true; manifest: GameManifest } | { ok: false; error: string }`
  - `compareSemver(a: string, b: string): -1 | 0 | 1`
  - Error codes in `packages/shared/src/errors.ts`: `game_not_found`, `game_disabled`, `game_manifest_invalid`, `game_bundle_invalid`, `game_already_installed`, `game_room_not_found`, `game_voice_required`, `game_update_failed`

- [ ] **Step 1: Write failing tests for manifest validation and semver comparison**

Create `packages/shared/src/games.test.ts` asserting:
- Valid v1 manifest returns `{ ok: true, manifest }`.
- Invalid `id` (uppercase, spaces, `../`, >32 chars) returns `{ ok: false }`.
- Non-64-hex `sha256`, invalid SemVer, `minPlayers > maxPlayers`, or traversal in `entry.*` returns `{ ok: false }`.
- `compareSemver('1.2.0', '1.10.0') === -1`, `compareSemver('2.0.0', '1.9.9') === 1`, `compareSemver('1.0.0', '1.0.0') === 0`.

- [ ] **Step 2: Run test to verify it fails**

Run: `pnpm --filter @veyvox/shared test -- games.test.ts` (or `npx vitest run packages/shared/src/games.test.ts`)
Expected: FAIL (module not found).

- [ ] **Step 3: Implement `packages/shared/src/games.ts` and register error codes in `packages/shared/src/errors.ts`**

Export all interfaces, `GAME_BRIDGE_PROTOCOL_VERSION = 1`, `GAME_ID_PATTERN = /^[a-z0-9][a-z0-9-]{1,31}$/`, `validateGameManifest`, and `compareSemver`. Register the new `ErrorCode` values in `packages/shared/src/errors.ts`.

- [ ] **Step 4: Run tests and shared build**

Run: `pnpm --filter @veyvox/shared build` and test command.
Expected: PASS, clean tsc build.

- [ ] **Step 5: Commit**

```bash
git add packages/shared/src/games.ts packages/shared/src/games.test.ts packages/shared/src/errors.ts
git commit -m "feat(shared): add game plugin manifest, bridge contracts, and error codes"
```

---

### Task 2: Database Schema & Migration (`juno_*` → `game_*` + Plugin Tables)

**Files:**
- Modify: `packages/server/src/db/schema.ts`
- Generate: `packages/server/drizzle/<next>_games_platform.sql` (via `pnpm --filter @veyvox/server db:generate`, plus idempotent `INSERT OR IGNORE` data copy from `juno_*` to `game_*` with `gameId = 'juno'`)
- Test: `packages/server/src/games/gameSchemaMigration.test.ts`

**Interfaces:**
- Consumes: Drizzle SQLite schema in `packages/server/src/db/schema.ts`
- Produces:
  - Tables: `installedGames`, `spaceEnabledGames`, `gameRoundResults`, `gameRoundParticipants`, `gamePlayerStats`
  - Column on `instanceSettings`: `defaultGamesSeeded: integer('default_games_seeded').notNull().default(0)`

- [ ] **Step 1: Write failing migration test**

In `packages/server/src/games/gameSchemaMigration.test.ts`:
- Create a disposable SQLite DB with legacy `juno_round_results`, `juno_round_participants` (`card_count`), and `juno_player_stats` populated with sample rows.
- Run the Drizzle migrations.
- Assert all rows exist in `game_round_results`, `game_round_participants` (`game_id = 'juno'`, `score = original card_count`), and `game_player_stats` (`game_id = 'juno'`, exact `total_xp`, `wins`, `completed_rounds`), and that `installed_games` and `space_enabled_games` exist with expected constraints.

- [ ] **Step 2: Run test to verify it fails**

Run: `pnpm --filter @veyvox/server test -- gameSchemaMigration.test.ts`
Expected: FAIL (tables do not exist).

- [ ] **Step 3: Update `packages/server/src/db/schema.ts` and generate migration**

Add `installedGames`, `spaceEnabledGames`, `gameRoundResults`, `gameRoundParticipants` (with nullable integer `score` and integer `place` >= 1), `gamePlayerStats`, and `instanceSettings.defaultGamesSeeded`. Keep `juno_*` table exports temporarily until Task 14 (Phase 2 cleanup) so existing Juno code keeps compiling during Phase 1, while the migration copies any existing `juno_*` data into `game_*` idempotently.
Run `pnpm --filter @veyvox/server db:generate`.

- [ ] **Step 4: Run migration test to verify it passes**

Run: `pnpm --filter @veyvox/server test -- gameSchemaMigration.test.ts`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add packages/server/src/db/schema.ts packages/server/drizzle/ packages/server/src/games/gameSchemaMigration.test.ts
git commit -m "feat(server): add generic game platform tables and migrate Juno history"
```

---

### Task 3: Secure Bundle Fetcher & Pure-TS `.tar.gz` Extractor

**Files:**
- Modify: `packages/server/src/utils/safeFetchTransport.ts` (optional `maxBytes` parameter, keeping 512 KB default)
- Modify: `packages/server/src/utils/ssrf.ts` (allow `maxBytes` option and optional `allowLoopbackDev` when `NODE_ENV !== 'production'`)
- Create: `packages/server/src/games/bundleInstaller.ts`
- Test: `packages/server/src/games/bundleInstaller.test.ts`

**Interfaces:**
- Consumes: `validateGameManifest` (Task 1), `safeFetch` in `packages/server/src/utils/ssrf.ts`
- Produces:
  - `fetchGameManifest(manifestUrl: string, etag?: string | null): Promise<{ status: 'not_modified' } | { status: 'ok'; manifest: GameManifest; etag: string | null }>`
  - `downloadAndExtractBundle(manifest: GameManifest, targetDir: string, options?: { maxBytes?: number }): Promise<void>`
  - `extractTarGzSafely(buffer: Buffer, destDir: string, maxExtractedBytes: number): Promise<void>`

- [ ] **Step 1: Write failing tests for tar-slip, symlink rejection, SHA-256 mismatch, size cap, and valid extraction**

In `packages/server/src/games/bundleInstaller.test.ts`:
- Valid `.tar.gz` with `server.mjs` and `web/index.html` extracts cleanly and matches `sha256`.
- Entry with `../evil.js` or `/etc/passwd` rejects without writing any files.
- Symlink / hardlink tar entry rejects.
- Decompressed size exceeding `maxExtractedBytes` rejects.
- SHA-256 mismatch rejects before extraction.

- [ ] **Step 2: Run test to verify it fails**

Run: `pnpm --filter @veyvox/server test -- bundleInstaller.test.ts`
Expected: FAIL.

- [ ] **Step 3: Implement `bundleInstaller.ts` and `maxBytes` support in `safeFetchTransport.ts` / `ssrf.ts`**

Use `node:zlib` (`gunzipSync` with `maxOutputLength`) + a clean USTAR/PAX tar reader (~100 lines, zero new npm deps) that normalizes paths, rejects `..`, absolute paths, symlinks/hardlinks, and validates `entry.server` + `entry.client` exist after extraction into a temp staging dir before atomic rename into `targetDir`.

- [ ] **Step 4: Run tests**

Run: `pnpm --filter @veyvox/server test -- bundleInstaller.test.ts ssrf.test.ts safeFetchTransport.test.ts`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add packages/server/src/utils/safeFetchTransport.ts packages/server/src/utils/ssrf.ts packages/server/src/games/bundleInstaller.ts packages/server/src/games/bundleInstaller.test.ts
git commit -m "feat(server): add secure game manifest fetcher and tar.gz bundle extractor"
```

---

### Task 4: Generic Game Progression Service & `tombstoneUser` Integration

**Files:**
- Create: `packages/server/src/games/gameProgression.ts`
- Modify: `packages/server/src/utils/userDeletion.ts`
- Test: `packages/server/src/games/gameProgression.test.ts`

**Interfaces:**
- Consumes: `gameRoundResults`, `gameRoundParticipants`, `gamePlayerStats` (Task 2), `GameRoundSettlementInput`, `GameRankingPage` (Task 1)
- Produces:
  - `settleGameRound(gameId: string, input: GameRoundSettlementInput): SettledRoundResult`
  - `readGameRanking(gameId: string, spaceId: string, viewerUserId: string, page: { limit: number; offset: number }): GameRankingPage`
  - `getSanitizedSpaceProfiles(spaceId: string, userIds: string[]): Record<string, SanitizedGameProfile>`

- [ ] **Step 1: Write failing tests for generic XP settlement, idempotency, SQL ranking, and user deletion**

In `packages/server/src/games/gameProgression.test.ts`:
- `settleGameRound('juno', input)` atomically inserts round/participants and increments `game_player_stats`; repeating with same `roundId` returns stored awards without double-incrementing.
- Rejects negative XP, non-integer XP, `place < 1`, deleted/bot users.
- Two different `gameId`s (`'juno'` and `'chess'`) in the same space maintain completely separate rankings and stats.
- `tombstoneUser(userId)` erases personal rows in `game_round_participants` and `game_player_stats` across all `gameId`s while preserving `game_round_results`.

- [ ] **Step 2: Run test to verify it fails**

Run: `pnpm --filter @veyvox/server test -- gameProgression.test.ts`
Expected: FAIL.

- [ ] **Step 3: Implement `gameProgression.ts` and update `userDeletion.ts`**

Port the atomic SQLite transaction and `rank()` pagination logic from `junoProgression.ts` into game-agnostic `gameProgression.ts`, scoping every query by `gameId`. Update `userDeletion.ts` to also delete from `gameRoundParticipants` and `gamePlayerStats`.

- [ ] **Step 4: Run tests**

Run: `pnpm --filter @veyvox/server test -- gameProgression.test.ts userDeletion`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add packages/server/src/games/gameProgression.ts packages/server/src/games/gameProgression.test.ts packages/server/src/utils/userDeletion.ts
git commit -m "feat(server): add generic game progression/ranking service and user deletion cleanup"
```

---

### Task 5: `GamePluginManager` (Runtime Load, Multi-Version Draining, Auto-Update, Default Juno Seed)

**Files:**
- Create: `packages/server/src/games/pluginTypes.ts`
- Create: `packages/server/src/games/gamePluginManager.ts`
- Modify: `packages/server/src/config.ts` (add `games.dataDir`, `games.defaultJunoManifestUrl`, `games.autoUpdateIntervalMs`)
- Test: `packages/server/src/games/gamePluginManager.test.ts`

**Interfaces:**
- Consumes: `bundleInstaller` (Task 3), `gameProgression` (Task 4), `installedGames`/`spaceEnabledGames`/`instanceSettings` (Task 2)
- Produces:
  - `GameHostContext`, `VeyvoxGameServerPlugin`, `GamePluginFactory` in `pluginTypes.ts`
  - `GamePluginManager`:
    - `boot(): Promise<void>` (seeds default Juno once if `!defaultGamesSeeded`, loads installed plugins from disk, starts 1s tick + 6h auto-update timer)
    - `installFromManifest(manifestUrl: string): Promise<InstalledGameInfo>`
    - `updateGame(gameId: string): Promise<InstalledGameInfo>`
    - `removeGame(gameId: string): Promise<void>`
    - `createRoom(channelId: string, gameId: string, userId: string, body: unknown, query: Record<string, string>): Promise<{ roomId: string; version: string; result: unknown }>`
    - `readRoom(channelId: string, gameId: string, roomId: string, userId: string, query: Record<string, string>): unknown`
    - `commandRoom(channelId: string, gameId: string, roomId: string, userId: string, body: unknown, query: Record<string, string>): unknown`
    - `listChannelRooms(channelId: string): GameRoomSummary[]`
    - `resolveAssetPath(gameId: string, version: string, relativePath: string): string | null`
    - `dispose(): void`

- [ ] **Step 1: Write failing tests covering install, multi-version draining, offline boot, and removal**

In `packages/server/src/games/gamePluginManager.test.ts` using local fixture `.tar.gz` bundles (v1.0.0 and v1.1.0 of a minimal test plugin):
- `installFromManifest` downloads, extracts, loads `server.mjs`, and creates a room on `1.0.0`.
- `updateGame` installs `1.1.0`: new rooms open on `1.1.0`, existing `1.0.0` room continues accepting commands and serving `1.0.0` assets, and when the `1.0.0` room closes, `1.0.0` is disposed and its directory removed.
- `boot()` with unreachable default manifest URL does not throw; marks `defaultGamesSeeded = 1` and stores `status: 'error'` so admin can retry; removing the default game does not re-seed it on next `boot()`.

- [ ] **Step 2: Run test to verify it fails**

Run: `pnpm --filter @veyvox/server test -- gamePluginManager.test.ts`
Expected: FAIL.

- [ ] **Step 3: Implement `pluginTypes.ts`, `gamePluginManager.ts`, and config fields**

Track `activeVersion` + `loadedVersions: Map<string, LoadedPluginVersion>` + `roomVersionMap: Map<string, string>` (keyed by `${channelId}:${gameId}:${roomId}`). On each 1s tick, call `plugin.tick()` for all loaded versions and drain any non-active version whose active room count reaches 0.

- [ ] **Step 4: Run tests**

Run: `pnpm --filter @veyvox/server test -- gamePluginManager.test.ts`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add packages/server/src/games/pluginTypes.ts packages/server/src/games/gamePluginManager.ts packages/server/src/games/gamePluginManager.test.ts packages/server/src/config.ts
git commit -m "feat(server): implement GamePluginManager with multi-version draining and auto-updates"
```

---

### Task 6: Game Platform REST Routes, Asset Serving, CSP & WebSocket Integration

**Files:**
- Create: `packages/server/src/routes/games.ts`
- Modify: `packages/server/src/utils/csp.ts` (add `'self'` to `frame-src` + export `buildGameAssetCsp(origin: string)`)
- Modify: `packages/server/src/index.ts` (register `gamesRoutes` and pass `GamePluginManager`)
- Modify: `packages/server/src/ws/handler.ts` (add `supportsGames: true` to `ready` payload)
- Test: `packages/server/src/routes/games.test.ts`
- Test: `packages/server/src/utils/csp.test.ts`

**Interfaces:**
- Consumes: `GamePluginManager` (Task 5), `readGameRanking` (Task 4), `authenticate`/`requireAdmin`, `hasPermission(MANAGE_SPACE/VIEW_CHANNEL/CONNECT)`
- Produces:
  - Admin routes: `GET/POST /api/admin/games`, `PATCH/DELETE /api/admin/games/:gameId`, `POST /api/admin/games/:gameId/update`
  - Space routes: `GET /api/spaces/:spaceId/games`, `PATCH /api/spaces/:spaceId/games/:gameId`, `GET /api/spaces/:spaceId/games/available`
  - Voice room routes: `GET /api/channels/:channelId/games`, `POST /api/channels/:channelId/games/:gameId/rooms`, `GET/POST /api/channels/:channelId/games/:gameId/rooms/:roomId`
  - Ranking route: `GET /api/spaces/:spaceId/games/:gameId/ranking`
  - Assets routes: `GET /api/games/:gameId/v/:version/assets/*`, `GET /api/games/:gameId/icon`, `GET /api/games/:gameId/cover`

- [ ] **Step 1: Write failing route & CSP tests**

In `packages/server/src/routes/games.test.ts` and `csp.test.ts`:
- Non-admin gets 403 on `/api/admin/games`; space member without `MANAGE_SPACE` gets 403 on `PATCH /api/spaces/:spaceId/games/:gameId`.
- Disabling a game in a space hides it from `/available` and blocks creating new rooms in that space.
- `/api/games/:gameId/v/:version/assets/index.html` returns `200`, `frame-ancestors 'self'`, and explicit server origin in `script-src`/`img-src`/`media-src`; path traversal (`../server.mjs`) returns `404`.
- Rate limits apply (1000/min on room GET, 5 creates/min, 60 commands/min).

- [ ] **Step 2: Run tests to verify they fail**

Run: `pnpm --filter @veyvox/server test -- routes/games.test.ts utils/csp.test.ts`
Expected: FAIL.

- [ ] **Step 3: Implement `routes/games.ts`, update `csp.ts`, `index.ts`, and `ws/handler.ts`**

Broadcast `game_updated { channelId, gameId, roomId, roomListChanged }` via `sendToChannel` and `space_games_updated { spaceId }` via `sendToSpace` when space/instance game availability changes.

- [ ] **Step 4: Run tests**

Run: `pnpm --filter @veyvox/server test -- routes/games.test.ts utils/csp.test.ts`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add packages/server/src/routes/games.ts packages/server/src/routes/games.test.ts packages/server/src/utils/csp.ts packages/server/src/utils/csp.test.ts packages/server/src/index.ts packages/server/src/ws/handler.ts
git commit -m "feat(server): add game platform REST routes, versioned asset serving, and CSP updates"
```

---

### Task 7: Web `gameStore`, `VeyvoxGameBridge` (`postMessage` + `AudioManager` Proxy) & Preference Migration

**Files:**
- Create: `packages/web/src/stores/gameStore.ts`
- Create: `packages/web/src/components/games/VeyvoxGameBridge.ts`
- Create: `packages/web/src/components/games/GameIframeHost.tsx`
- Modify: `packages/web/src/hooks/useWebSocket.ts` (handle `supportsGames`, `game_updated`, `space_games_updated`)
- Modify: `packages/web/src/stores/authStore.ts` (reset `useGameStore` on logout/account switch)
- Test: `packages/web/src/stores/gameStore.test.ts`
- Test: `packages/web/src/components/games/VeyvoxGameBridge.test.ts`

**Interfaces:**
- Consumes: `VeyvoxGameBridgeHostMessage`/`ClientMessage` (Task 1), REST routes (Task 6), `AudioManager`
- Produces:
  - `useGameStore`: tracks `supported`, `availableGames`, `channelRooms` (list of active rooms in current voice channel), `joinedRoom: { gameId, version, roomId } | null`, `focused: boolean`, `joinRoom(...)`, `createAndJoinRoom(...)`, `leaveRoom()`, `setFocused(boolean)`, `refreshRooms()`, `onWsInvalidated(...)`
  - `GameIframeHost`: mounts `<iframe sandbox="allow-scripts" src="/api/games/.../v/.../assets/index.html">`, wires `VeyvoxGameBridge` (API proxy, scoped `localStorage` with automatic `backspace-juno-preferences` migration for `juno`, and `AudioManager` SFX/music proxy with path validation rejecting `..`)

- [ ] **Step 1: Write failing unit tests for `gameStore` and `VeyvoxGameBridge`**

In `VeyvoxGameBridge.test.ts` and `gameStore.test.ts`:
- `game:api_request` proxies authenticated fetch to `/api/channels/:channelId/games/:gameId/rooms/:roomId` without exposing JWT.
- `game:storage_get` for `gameId === 'juno'` migrates `backspace-juno-preferences` into `veyvox-game-pref:juno:` on first read.
- `game:audio_play_sfx` / `game:audio_music_play` routes through `AudioManager` and rejects `assetPath` containing `..` or external URLs.
- Joining a room mounts the session; users who haven't joined receive room summaries for tiles without mounting any iframe or playing audio.

- [ ] **Step 2: Run tests to verify they fail**

Run: `pnpm --filter @veyvox/web test -- gameStore.test.ts VeyvoxGameBridge.test.ts`
Expected: FAIL.

- [ ] **Step 3: Implement `gameStore.ts`, `VeyvoxGameBridge.ts`, `GameIframeHost.tsx`, and wire WS/auth**

Ensure `focused` tracks the exact same pause conditions Juno uses today (mosaic focus, `document.visibilityState`, `ui.activeModal`, soundboard/screen-share/incoming-call overlays, mobile screen stack, deafen).

- [ ] **Step 4: Run tests**

Run: `pnpm --filter @veyvox/web test -- gameStore.test.ts VeyvoxGameBridge.test.ts`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add packages/web/src/stores/gameStore.ts packages/web/src/stores/gameStore.test.ts packages/web/src/components/games/VeyvoxGameBridge.ts packages/web/src/components/games/VeyvoxGameBridge.test.ts packages/web/src/components/games/GameIframeHost.tsx packages/web/src/hooks/useWebSocket.ts packages/web/src/stores/authStore.ts
git commit -m "feat(web): add generic gameStore, sandboxed iframe host, and audio/API bridge"
```

---

### Task 8: Redesigned `GamesPicker` & Explicit "Join Game Room" Voice Mosaic (`GameSession`, `GameTile`, `GameStage`)

**Files:**
- Create: `packages/web/src/components/games/GameSession.tsx`
- Create: `packages/web/src/components/games/GameTile.tsx`
- Create: `packages/web/src/components/games/GameStage.tsx`
- Modify: `packages/web/src/components/games/GamesPicker.tsx` (remove `ComingSoonTile`, rich Aether Drift cards + existing rooms vs create new room flow)
- Modify: `packages/web/src/components/games/GamesButton.tsx` (bind to `useGameStore`)
- Modify: `packages/web/src/components/layout/AppLayout.tsx`
- Modify: `packages/web/src/components/layout/MobileVoiceFullScreen.tsx`
- Modify: `packages/web/src/components/voice/VoiceGrid.tsx`
- Modify: `packages/web/src/components/voice/VoiceControlBar.tsx`
- Modify: `packages/web/src/components/voice/VoiceControls.tsx`
- Modify: i18n catalogs (`packages/web/src/i18n/locales/{en,pt-BR}/voice.json`, etc.)
- Test: `packages/web/src/components/games/GamesPicker.test.tsx`
- Test: `packages/web/src/components/games/GameSession.test.tsx`

**Interfaces:**
- Consumes: `useGameStore`, `GameIframeHost` (Task 7)
- Produces: Multi-room mosaic tiles with explicit **"Entrar na sala de jogo"** CTA (matching screen-share watch tile UX), `GameStage` focused view (desktop + mobile `voice-full`), and redesigned `GamesPicker`.

- [ ] **Step 1: Write failing tests for `GamesPicker` and `GameTile`/`GameSession`**

Test that:
- `GamesPicker` renders enabled games from `useGameStore.availableGames`, never renders `Jolf`/`Juns`/`Jace`, and when active rooms exist for a selected game, offers both "Join existing room" and "Create new room".
- `GameTile` renders a "Join game room" button for rooms the user hasn't joined yet; clicking it calls `joinRoom` and focuses `GameStage`.
- Multiple simultaneous game rooms in the same voice channel render as separate tiles in `VoiceGrid`.

- [ ] **Step 2: Run tests to verify they fail**

Run: `pnpm --filter @veyvox/web test -- GamesPicker.test.tsx GameSession.test.tsx`
Expected: FAIL.

- [ ] **Step 3: Implement components, wire into voice UI, and add all i18n strings**

Follow Aether Drift strictly (`.glass*`, `#7c6cf6` accents, responsive container layout, keyboard focus trap & Escape handling).

- [ ] **Step 4: Run tests and i18n check**

Run: `pnpm --filter @veyvox/web test -- GamesPicker.test.tsx GameSession.test.tsx` and `pnpm check:i18n`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add packages/web/src/components/games/ packages/web/src/components/layout/ packages/web/src/components/voice/ packages/web/src/i18n/
git commit -m "feat(web): redesign GamesPicker and add multi-room voice mosaic with explicit join flow"
```

---

### Task 9: Instance Settings "Games" Panel & Space Settings "Games" Panel

**Files:**
- Create: `packages/web/src/components/modals/instanceSettingsPanels/GamesPanel.tsx`
- Create: `packages/web/src/components/modals/spaceSettingsPanels/SpaceGamesPanel.tsx`
- Modify: Instance Settings modal (register "Games" tab)
- Modify: `packages/web/src/components/modals/SpaceSettings.tsx` (register "Games" tab alongside Members, Roles, Bans)
- Modify: i18n catalogs (`packages/web/src/i18n/locales/*/admin.json`, `settings.json`, `spaces.json`)
- Test: `packages/web/src/components/modals/instanceSettingsPanels/GamesPanel.test.tsx`
- Test: `packages/web/src/components/modals/spaceSettingsPanels/SpaceGamesPanel.test.tsx`

**Interfaces:**
- Consumes: `/api/admin/games*` and `/api/spaces/:spaceId/games*` (Task 6)
- Produces: Instance admin CRUD UI (add by manifest URL with trust notice, status badge, auto-update toggle, enabled-by-default toggle, manual Update button, Remove with confirmation) and Space admin enable/disable list UI.

- [ ] **Step 1: Write failing tests for both panels**

Test adding a game by manifest URL, triggering manual Update, toggling auto-update, removing with confirmation in `GamesPanel`; test listing instance games and toggling enable/disable in `SpaceGamesPanel` (and verifying space admins have no "Add URL" input).

- [ ] **Step 2: Run tests to verify they fail**

Run: `pnpm --filter @veyvox/web test -- GamesPanel.test.tsx SpaceGamesPanel.test.tsx`
Expected: FAIL.

- [ ] **Step 3: Implement both panels with Aether Drift styling and i18n**

Use `.input-standard`, `.glass*`, clear status pills (`installed`/`installing`/`error` with `lastError` tooltip/details), and accessible toggles.

- [ ] **Step 4: Run tests and i18n check**

Run: `pnpm --filter @veyvox/web test -- GamesPanel.test.tsx SpaceGamesPanel.test.tsx` and `pnpm check:i18n`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add packages/web/src/components/modals/ packages/web/src/i18n/
git commit -m "feat(web): add Games management panels in Instance Settings and Space Settings"
```

---

### Task 10: Update Veyvox Subsystem Docs & Dockerfile Verification

**Files:**
- Create: `docs/systems/games-platform.md`
- Modify: `docs/systems/database.md`, `docs/systems/api.md`, `docs/systems/websocket.md`, `docs/systems/admin.md`, `docs/systems/web-security.md`, `docs/systems/spaces.md`
- Verify: `Dockerfile` (ensure `packages/server/src/games/` and `data/games/` runtime path work cleanly)

- [ ] **Step 1: Write `docs/systems/games-platform.md` and update affected subsystem docs**

Document manifest schema v1, `VeyvoxGameServerPlugin`, `VeyvoxGameBridge`, multi-version draining, security/CSP model, and instance/space governance.

- [ ] **Step 2: Verify Veyvox build, typecheck, and lint**

Run: `pnpm build; pnpm typecheck; pnpm lint`
Expected: Exit 0 with 0 warnings.

- [ ] **Step 3: Commit**

```bash
git add docs/systems/
git commit -m "docs: document game plugin platform across subsystem specs"
```

---

## Phase 2 — Extract Juno to `bernardokcosta/Juno` & Clean Veyvox

### Task 11: Initialize `bernardokcosta/Juno` Repository (AGPL-3.0, README, Monorepo Structure)

**Files (in new local clone `../Juno` pointing to `git@github.com:bernardokcosta/Juno.git`):**
- Create: `LICENSE` (exact GNU AGPL-3.0-only copy from Veyvox)
- Create: `README.md` (overview, features/special cards, how to add to Veyvox via `manifest.json`, GitHub Pages link, local dev/build instructions)
- Create: `package.json`, `pnpm-workspace.yaml`, `tsconfig.base.json`, `.gitignore`
- Create: `.github/workflows/release.yml` (on `v*` tag: test, build `server.mjs` + `web/`, create `.tar.gz`, compute SHA-256, publish GitHub Release, update `manifest.json`)

- [ ] **Step 1: Initialize repo, add remote `git@github.com:bernardokcosta/Juno.git`, scaffold workspace + LICENSE + README**

- [ ] **Step 2: Verify `pnpm install` works cleanly in `../Juno`**

Run: `pnpm install` (in `../Juno`)
Expected: Exit 0.

- [ ] **Step 3: Commit initial scaffold**

```bash
git add .
git commit -m "chore: initialize Juno repository with AGPL-3.0 license and workspace"
```

---

### Task 12: Port Juno Engine & Server Plugin (`packages/engine` + `packages/server-plugin`)

**Files (in `../Juno`):**
- Create: `packages/engine/src/` — port `juno.ts` (shared types), `junoRooms.ts` (`juno.ts` server engine adapted for multi-room `roomId` per channel), `junoBot.ts`, `junoPizza.ts`, `junoStandings.ts` + all existing unit test suites (`juno.test.ts`, `junoBot.test.ts`, `junoDuos.test.ts`, `junoGalinhauves.test.ts`, `junoIntoxicated.test.ts`, `junoMemory.test.ts`, `junoMonarch.test.ts`, `junoPizza.test.ts`, `junoReports.test.ts`, `junoStacking.test.ts`, `junoStandings.test.ts`, `junoZika.test.ts`).
- Create: `packages/server-plugin/src/index.ts` — implements `createGamePlugin(host: GameHostContext): VeyvoxGameServerPlugin`, builds into self-contained `dist/server.mjs` via `esbuild`.
- Test: `packages/server-plugin/src/index.test.ts`

- [ ] **Step 1: Port engine & all 12+ Juno unit test suites into `packages/engine`**

- [ ] **Step 2: Run engine tests**

Run: `pnpm --filter @juno/engine test`
Expected: All existing Juno rules/cards/duos/stacking/bots/reports tests PASS.

- [ ] **Step 3: Implement `packages/server-plugin` and bundle `server.mjs`**

Wire `host.progression.settleRound`, `host.progression.readRanking`, `host.getProfiles`, `host.isUserInVoice`, `host.notifyChannel`, and multi-room support (`create`, `join`, `leave`, `play`, `draw`, `pass`, `announce`, `addBot`, `removeBot`, `report`, `options`, `rematch`).

- [ ] **Step 4: Run plugin tests and build `server.mjs`**

Run: `pnpm --filter @juno/server-plugin test && pnpm --filter @juno/server-plugin build`
Expected: PASS and single-file `dist/server.mjs` produced.

- [ ] **Step 5: Commit**

```bash
git add packages/engine packages/server-plugin
git commit -m "feat: port Juno engine and Veyvox server plugin"
```

---

### Task 13: Port Juno Frontend (`packages/web`) with `JunoTransport` & `VeyvoxBridgeTransport`

**Files (in `../Juno`):**
- Create: `packages/web/src/transport/types.ts` (`JunoTransport` interface: `readState`, `sendCommand`, `readRanking`, `onInvalidated`, `storage`, `audio`, `capabilities`)
- Create: `packages/web/src/transport/veyvoxBridge.ts` (implements `JunoTransport` over `postMessage` to `VeyvoxGameBridge`, routing SFX & music through host `AudioManager`)
- Port: all Juno React components (`JunoTable`, `JunoCard`, `JunoPizzaEffects`, `JunoMonarchPicker`, `JunoZikaEffects`, `JunoGalinhauvesEffects`, `JunoSounds`, `JunoMusic`, `JunoSettings`, `JunoRules`, `JunoRanking`, `juno.css`, etc.), Juno i18n catalogs, and all `public/games/juno/*` art/audio assets + `icon.webp` / `cover.webp`.
- Create: `scripts/pack-plugin.mjs` (bundles `server.mjs` + `web/` into `dist/juno-plugin-<version>.tar.gz` and prints SHA-256 + updates `manifest.json`).
- Test: `packages/web/src/transport/veyvoxBridge.test.ts` + ported Juno UI tests.

- [ ] **Step 1: Port Juno web UI, assets, i18n, and implement `VeyvoxBridgeTransport`**

Ensure every audio cue (`JunoSounds`) and `JunoMusic` uses `transport.audio` when inside Veyvox (respecting `focused`, `deafened`, `sfxVolume`, and `AudioManager` output device) and direct HTML5/Web Audio when standalone.

- [ ] **Step 2: Run Juno web tests and build plugin bundle**

Run: `pnpm --filter @juno/web test && pnpm pack:plugin`
Expected: PASS; `dist/juno-plugin-1.0.0.tar.gz` and `manifest.json` generated.

- [ ] **Step 3: End-to-end integration check inside Veyvox**

Load the generated local `manifest.json` into Veyvox dev server (`pnpm dev`), verify every item in Spec Section 6.2 (cards, bots, audio/music focus pause, preferences migration, ranking/XP migration, desktop + mobile).

- [ ] **Step 4: Commit & push `v1.0.0` to `git@github.com:bernardokcosta/Juno.git`**

```bash
git add .
git commit -m "feat: port Juno web client and plugin packaging"
git push -u origin main
git tag v1.0.0
git push origin v1.0.0
```

---

### Task 14: Remove All Legacy Juno Code from Veyvox & Point Default Manifest to `bernardokcosta/Juno`

**Files (in `veyvox`):**
- Modify: `packages/server/src/config.ts` (set default `DEFAULT_JUNO_MANIFEST_URL` to `https://raw.githubusercontent.com/bernardokcosta/Juno/main/manifest.json`)
- Modify: `packages/server/src/db/schema.ts` + generate cleanup migration dropping legacy `juno_round_results`, `juno_round_participants`, `juno_player_stats` (after confirming data was migrated in Task 2)
- Remove:
  - `packages/shared/src/juno.ts`
  - `packages/server/src/games/juno*.ts` (all legacy Juno files & tests)
  - `packages/server/src/routes/juno*.ts`
  - `packages/server/src/dev/junoPreview*.ts`
  - `packages/web/src/stores/juno*.ts`
  - `packages/web/src/audio/junoMusic*.ts`
  - `packages/web/src/components/games/Juno*.tsx`, `juno*.ts`, `juno.css`, `ComingSoonTile.tsx`
  - `packages/web/src/dev/juno-pizza-preview.tsx`, `packages/web/dev-juno-pizza.html`
  - `packages/web/public/games/juno/`
  - `scripts/gen-juno-compact.mjs`
  - `docs/systems/juno.md`
- Modify: `packages/server/src/index.ts`, `packages/server/src/ws/handler.ts`, `packages/server/src/utils/userDeletion.ts`, `packages/shared/src/errors.ts` (remove `juno_*` legacy codes), `packages/web/src/i18n/` (remove obsolete Juno-only keys), `package.json` (`preview:juno` script).

- [ ] **Step 1: Remove all legacy Juno files and references from Veyvox**

- [ ] **Step 2: Run full Veyvox verification suite**

Run:
```bash
pnpm build
pnpm typecheck
pnpm --filter @veyvox/server typecheck:e2e
pnpm --filter @veyvox/desktop build:ts
pnpm lint
pnpm -r test
```
Expected: All pass with 0 errors and 0 warnings (run `pnpm lint:prune` if any suppressions became stale).

- [ ] **Step 3: Commit**

```bash
git add -A
git commit -m "refactor: remove embedded Juno files now loaded via game plugin platform"
```

---

## Phase 3 — Juno Standalone on GitHub Pages

### Task 15: WebRTC P2P Standalone Transport & Room-Code Lobby in `bernardokcosta/Juno`

**Files (in `../Juno`):**
- Create: `packages/web/src/transport/standaloneP2P.ts` (implements `JunoTransport` using `packages/engine` on the host browser + WebRTC DataChannels via permissive MIT/ISC library `trystero` or `peerjs`, sending only per-player private projections)
- Create: `packages/web/src/components/StandaloneLobby.tsx` (nickname input, "Criar sala" / "Entrar com código" 6-char code, shareable `?room=XXXXXX` link, host-disconnected banner)
- Modify: `packages/web/src/App.tsx` (auto-detect iframe `VeyvoxBridgeTransport` vs standalone `StandaloneP2PTransport`; hide ranking tab and XP banners when `capabilities.ranking === false`)
- Test: `packages/web/src/transport/standaloneP2P.test.ts`

- [ ] **Step 1: Write failing tests for `StandaloneP2PTransport`**

Assert that:
- Host creates a room with 6-char code and runs `packages/engine` locally.
- Remote peer receives only their own private hand (never opponent hands or deck order).
- Play/draw/pass/special cards/bots/options work over mocked P2P channel.
- Host disconnect notifies peers cleanly.

- [ ] **Step 2: Run test to verify it fails**

Run: `pnpm --filter @juno/web test -- standaloneP2P.test.ts`
Expected: FAIL.

- [ ] **Step 3: Implement `standaloneP2P.ts`, `StandaloneLobby.tsx`, and wire `App.tsx`**

- [ ] **Step 4: Run tests and standalone build**

Run: `pnpm --filter @juno/web test && pnpm --filter @juno/web build:pages`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add packages/web
git commit -m "feat(web): add standalone P2P WebRTC transport and room-code lobby"
```

---

### Task 16: GitHub Pages Deployment Workflow & Final Verification

**Files (in `../Juno`):**
- Create: `.github/workflows/pages.yml` (builds `packages/web` with GitHub Pages base path `/Juno/` and deploys via `actions/deploy-pages`)
- Modify: `README.md` (verify live GitHub Pages URL `https://bernardokcosta.github.io/Juno/` and manifest URL)

- [ ] **Step 1: Add `.github/workflows/pages.yml` and test production build with `/Juno/` base path**

Run: `pnpm --filter @juno/web build:pages`
Expected: Exit 0, all asset URLs resolve under `/Juno/`.

- [ ] **Step 2: Commit & push to `git@github.com:bernardokcosta/Juno.git`**

```bash
git add .github/workflows/pages.yml README.md
git commit -m "ci: add GitHub Pages deployment for standalone Juno"
git push origin main
```

---

## Self-Review Checklist (Completed)

1. **Spec coverage:** Every requirement in `docs/superpowers/specs/2026-12-09-games-platform-and-juno-extraction-design.md` maps to a task: manifest + bundle SHA-256 (Tasks 1, 3), DB schema + Juno XP migration + `tombstoneUser` (Tasks 2, 4), `GamePluginManager` with multi-version draining, auto-update, offline-safe default Juno seed (Task 5), REST/WS/assets/CSP (Task 6), `gameStore` + opaque iframe bridge + `AudioManager` proxy + preference migration (Task 7), redesigned `GamesPicker` + explicit "Join game room" multi-room mosaic (Task 8), Instance & Space "Games" panels (Task 9), docs (Task 10), Juno repo extraction + AGPL-3.0 + README + CI release + 100% parity + Veyvox cleanup (Tasks 11–14), GitHub Pages P2P standalone (Tasks 15–16).
2. **Type consistency:** `GameManifest`, `GameRoomSummary`, `VeyvoxGameServerPlugin`, `GameHostContext`, `VeyvoxGameBridgeHostMessage`/`ClientMessage`, and `JunoTransport` names match across all tasks.
3. **Review Focus:** All 5 high-risk failure modes are explicitly pinned to unit/integration tests in Tasks 2, 3, 4, 5, 6, and 7.
