# AGENTS.md — Veyvox

Self-hosted Discord alternative (AGPL-3.0-only, independently maintained fork). TypeScript strict monorepo: pnpm workspaces, Node `^22.22.2 || ^24.15.0 || >=26.0.0` + pnpm 10 (`.nvmrc` selects Node 24, which Docker and the current CI use).

## Commands

```bash
pnpm install
cp .env.example .env          # then set JWT_SECRET (openssl rand -hex 32, min 32 chars)
pnpm dev                      # server :3005 + web :5173 (dev ignores PORT; prod uses 3000)
pnpm dev:server               # API + WebSocket only
pnpm dev:web                  # Vite dev server only

pnpm build                    # shared → server → web; order matters, do not parallelize
pnpm typecheck                # shared build + pnpm -r typecheck + i18n check
pnpm check:i18n               # same check web build runs first; fails on literal UI strings / missing keys
pnpm --filter @veyvox/server typecheck:e2e  # e2e suites NOT covered by server tsc (src-only tsconfig)
pnpm --filter @veyvox/desktop build:ts      # desktop is NOT part of pnpm build; CI typechecks it separately

pnpm lint                     # eslint flat config, --max-warnings 0
pnpm lint:prune               # run after FIXING a suppressed violation (see below)

pnpm -r test                                          # all suites, including disposable native/upgrade e2e
pnpm test:tooling                                     # scripts/flatpak/desktop-packaging tests; not in pnpm -r test, CI runs both
pnpm --filter @veyvox/server test -- <file|pattern>  # single server test
pnpm --filter @veyvox/web test -- <file|pattern>     # single web test
```

CI (`ci.yml`) gates PRs on: build+test (Node 24), lint, native capture checks, the Android APK build and emulator run (`mobile-android.yml`), and an amd64 container-image build with a smoke test and Trivy gate. `security.yml` and CodeQL are separate required checks. The declared Node ranges match jsdom 31; they are not a claim of separate Node 22/26 CI legs.

## Gotchas (read before touching code)

- **Build order is fixed: shared → server → web.** The root `pnpm build` sequences them (`&&`); keep that order and don't parallelize. (Shared `exports` resolve to `src/*.ts` directly, so downstream `tsc` reads shared source — no stale-dist failure mode.)
- **Web build fails on i18n before tsc.** Any user-facing string must go through the catalogs (`docs/systems/localization.md`); server errors use the `ErrorCode` wire contract (`sendError`/`describeError`). Pending unconverted files live in `scripts/i18n-pending.txt` (`--write-pending` regenerates it).
- **Server `tsc` ignores tests.** `packages/server/tsconfig` covers `src/**/*` only; e2e suites need the separate `typecheck:e2e` step.
- **`pnpm lint` failure about stale suppressions is the point.** Pre-existing violations are counted in `eslint-suppressions.json`. If you fixed one, the run errors — run `pnpm lint:prune` and commit the smaller file. Never hand-edit suppressions to silence a new violation.
- **Dockerfile copies paths one by one.** A build script that reads a new top-level path passes lint/typecheck/tests and still breaks the image. Add the `COPY` line; CI's `build-image` job catches misses.
- **Desktop native module warns and continues.** `pnpm install` rebuilding `uiohook-napi` needs a C++ toolchain (`make`, `g++`, `python3`); without it install warns and skips — server/web/Docker are unaffected. Only install the toolchain for desktop work.
- **`data/` (backspace.db + uploads/ + backups/ + games/ + diagnostics/) is runtime state**, mounted at `/app/data` in the container. Never commit it, never delete it to "reset" someone else's instance.
- **DB migrations run automatically at boot with a pre-migration snapshot.** Workflow: edit `packages/server/src/db/schema.ts` → `pnpm --filter @veyvox/server db:generate` → commit both. Never hand-edit `packages/server/drizzle/*.sql`.

## Layout

```
packages/shared/  — types, permissions, constants, activities, errors (compiled first)
packages/server/  — Fastify 5 API + WS; entry src/index.ts, env src/config.ts,
                    schema src/db/schema.ts, migrations drizzle/, routes src/routes/, realtime src/ws/,
                    game plugin host src/games/
packages/web/     — React 19 + Vite + Tailwind 3 + Zustand 5 SPA (served by server in prod)
packages/desktop/ — Electron 45 wrapper (main, preload, keybinds); packaged by release.yml (electron-builder matrix, all OSes)
packages/mobile/  — Android WebView shell (Java in android/, built by scripts/build-android.mjs)
scripts/          — one-off Node tooling (bump-version, check-i18n, gen-icons, load/); NOT workspace packages
```

## Rules

- **One selected server, native IDs.** Use the authenticated native account ID for comparisons, permissions and calls, and the existing primary API/socket. Current-server metadata scopes caches/transfers/drafts, never alternate credentials. Preserve exact legacy usernames; do not infer identity from `@` or revive peer routing. See `client-federation.md`.
- **TypeScript strict, no `any`. Complete implementations only** — no placeholders, TODO stubs, or partial components. Match surrounding patterns; don't introduce new ones.
- **No new dependencies without justification.** Must be permissive (MIT/ISC/Apache-2.0/BSD) or weak-copyleft only at arm's length. Never strong copyleft (GPL/AGPL) or SSPL/BUSL/non-commercial — incompatible with `AGPL-3.0-only`.
- **Architectural changes need a design note first** (a short issue laying out problem, approach, and alternatives): new global mechanisms, framework deps/platforms, DB schema, REST/WS contracts, permission model, preload bridge, or anything spanning >2 subsystems.
- **Update `docs/systems/*.md` in the same PR when you change** schema, API routes, WS events, permissions, voice, design system, or localization. Never for plain UI/logic fixes.
- **Design system "Aether Drift"** (`docs/systems/design-system.md`): floating elements use glass (`.glass*`), never `bg-surface-elevated`; form inputs use `.input-standard` / `.input-search` / `.input-embedded` / `.input-danger` (no resting borders); brand primary `#7c6cf6`.
- **PR-ready means**: `pnpm build` + both dev servers start clean + affected tests pass + `pnpm lint` exits 0 + spec updated + you ran the thing (screenshot/recording for packaging or UI changes).

## Subsystem specs

One file per subsystem under `docs/systems/` — **read the one you touch before changing it**: `database`, `api`, `websocket`, `federation`, `client-federation`, `permissions`, `voice`, `auth`, `bots`, `webhooks`, `dm-system`, `push`, `spaces`, `social`, `sounds`, `soundboard`, `games-platform`, `activity-presence`, `admin`, `uploads`, `embeds`, `search`, `desktop`, `desktop-security`, `mobile-ui`, `mobile-native`, `message-list`, `design-system`, `localization`, `telemetry`, `diagnostics`, `directory`, `project-hub`, `deployment`, `security-scanning`, `web-security` (all `.md`).
