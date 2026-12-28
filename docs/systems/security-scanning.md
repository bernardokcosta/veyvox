# Security Scanning & Supply-Chain Assurance

This is the current fork's scanning and repository-governance contract, not the
upstream repository's historical alert/settings inventory. Workflow success,
uploaded results and merge protection are distinct signals. An empty GitHub alert
list does **not** prove that a published image is vulnerability-free.

## Workflows

| File | Purpose | Trigger | Enforcement |
|------|---------|---------|-------------|
| `.github/workflows/ci.yml` | Lint and types, clients and tooling, Rust with the end-to-end tests and a short run of the [benchmarks](../../benchmarks/README.md), voice and video, container image with Trivy, Windows native capture, Android | Every PR; master pushes | `Build & test` fails when any of them does |
| `.github/workflows/security.yml` | Full-history Gitleaks, OSV dependencies, Trivy config and licenses | Every PR; master pushes; weekly | Four separate enforcing checks |
| `.github/workflows/codeql.yml` | Static analysis of TypeScript, Rust and the workflows, without a build | PR; master pushes; weekly | Analysis status plus separate alert-based merge protection |
| `.github/workflows/docker-publish.yml` | Published image scan, SBOM and provenance | Tag push; manual | Blocks publication on fixable HIGH/CRITICAL findings, for each architecture |
| `.github/dependabot.yml` | npm, Cargo, GitHub Actions and Dockerfile update PRs | Weekly | Updates must pass ordinary PR checks |

`native-sdr-capture.yml` and `mobile-android.yml` are called by CI and by the release of a
tag. Nothing else starts them but a person.

**What a pull request runs.** The long jobs run only when a file they are about changed:
`scripts/ci-changes.mjs` decides that and `scripts/ci-changes.test.mjs` has examples. A push
to master runs everything. A skipped job counts as passed in `Build & test`, a cancelled one
does not. actionlint checks the workflows in the `lint` job.

**Caches.** The jobs in Rust share `target` through `Swatinem/rust-cache`; only master writes
it, so pull requests do not push each other out of the 10 GB GitHub gives a repository. The
layers of the image are in the cache of Actions.

## Tiered policy

- **Secrets:** any non-excepted Gitleaks finding fails `Secret scan (gitleaks)`.
  Checkout uses full Git history. The action emits a redacted report/log; the job
  does not separately upload secret SARIF to the code-scanning dashboard.
- **Dependencies:** `Dependency scan (OSV-Scanner)` fails for any vulnerability not
  covered by the explicit expiring exception in `osv-scanner.toml`. It is not
  limited to fixable or HIGH/CRITICAL findings.
- **IaC and licenses:** `IaC/config scan (Trivy)` and
  `License compliance scan (Trivy)` set `exit-code: '1'` and severity
  `HIGH,CRITICAL`. Merely uploading SARIF is not enforcement.
- **CodeQL:** require completed analysis and block new high/critical security
  alerts with the repository's code-scanning rule. A successful analysis job
  alone is not alert-based merge protection.
- **Image:** a fixable HIGH/CRITICAL finding in the amd64 image fails the `image` job
  of CI and stops the publication workflow.
### Historical secret-scan exceptions

The 2026-11-09 scheduled Gitleaks 8.24.3 run
[42632232304](https://github.com/bernardokcosta/veyvox/actions/runs/42632232304)
reported 16 historical `generic-api-key` matches. Each was checked against its
original commit and context, without publishing matched values:

| Classification | Count | Evidence |
|----------------|-------|----------|
| Natural-language prose | 3 | Auth comments and a design instruction containing authenticated/S2S-proof-gated wording, not credentials |
| Disposable-container example | 1 | Synthetic JWT environment value in a named local hardening-test command |
| Mocked test configuration | 12 | Explicitly test-prefixed JWT literals inside `vi.mock` configurations |

The commit that brought the server in Rust (2026-12-28) has 8 more: made-up values of
tests, seven of them `0123456789abcdef` and one a token of an account that never was.
The tests now use values that no scanner takes for a secret.

`.gitleaksignore` records **one full commit/path/rule/line fingerprint per match**,
each with a safe rationale. There are no whole-file, rule-wide, global-fingerprint
or history exclusions. A match added in a different commit is not ignored, even
at the same path and line. Do not rewrite history to remove these fixtures.

`scripts/gitleaks-policy.test.mjs` checks syntax, uniqueness, rationale and
historical blob existence. `scripts/verify-gitleaks-policy.mjs` exercises the real
scanner in an isolated temporary Git repo: detect a generated synthetic fixture
(exit 2), ignore only its first commit (exit 0), then remove/reintroduce it at the
same path/line in a new commit (exit 2). It runs in the security job after the
pinned action installs Gitleaks. It never uses provider credentials or prints the
synthetic value. Any genuine or uncertain secret requires investigation and
rotation/revocation decisions, not another broad exception.

### What is left open, and why

`osv-scanner.toml` has two exceptions, until 2027-06-28: `paste`
(RUSTSEC-2024-0436) and `basic-toml` (RUSTSEC-2026-0374). Neither has a known
vulnerability; their authors stopped working on them. Both come with mediasoup and run
only while `veyvox-media` is compiled. A newer mediasoup without them ends the exceptions.

glob 11 (GHSA-3g3m-2fjr-6pw4, GHSA-qxr8-q827-836c) builds the service worker: the
`workbox-build>glob` override takes 14, where both are fixed, as workbox-build still
asks for 11.

On 2026-11-10 the
deepmerge 4.3.1 CVE-2026-93753 / GHSA-gcqx-w48m-w2h4 waiver was removed by
eliminating the vulnerable package, not by dismissing its alert or downgrading.

The sole current parent, node-resolve 16.1.0 through Workbox/vite-plugin-pwa,
used deepmerge only to clone a private data-only defaults constant. The versioned
`patches/@rollup__plugin-node-resolve@16.1.0.patch` replaces that one call with
structuredClone in both CJS/ESM; the exact parent edge is removed with the existing
pnpm override mechanism. No generic merge library/API is substituted and no new
dependency is added. Root/installed lockfile and actual resolver tests verify
absence, frozen defaults, independent instances and real Rollup resolution.
The production Workbox build must still pass. Remove the patch/override only
when an upstream version no longer needs the vulnerable edge or ships a verified
fix; rerun the same checks. Node's supported ranges all provide structuredClone.

On 2026-12-22 the parse5 7.3.0 (GHSA-wp8c-jm64-5g84) and domutils 3.2.2 findings
were removed by replacing cheerio 1.2.0, whose latest release still requires both
vulnerable lines, with htmlparser2 12 for link-preview metadata. plist 3.1.0
(GHSA-rwwr-mcmf-whxp) is build-time only: the `plist` override forces 5.x on
app-builder-lib, @electron/osx-sign and @electron/universal, which still declare
3.x. Remove that override once those packages accept a patched version.

### The image scan

CI gates the same amd64 image it boots in the `image` job on fixable
high and critical findings. The publication workflow applies that same
threshold before pushing and retains the SARIF report.

## Triage and supply-chain safeguards

- Classify findings by actual placement: server image, browser bundle, installed
  desktop app or build-only tooling. Inspect `pnpm -r why <package>` and manifests;
  a tool's name alone does not establish whether it ships.
- Record fixed, deferred or dismissed outcomes with evidence. GitHub alert IDs
  and settings from the upstream repository do not transfer to this fork.
- Keep `paths-ignore` in `.github/codeql/codeql-config.yml` limited to tests. They model
  attacker behavior; never exclude shipped code to silence a finding. Runtime/security
  assumptions belong in [web-security.md](web-security.md) and
  [desktop-security.md](desktop-security.md), not a stale alert-number register.
- `.trivyignore` contains only DS-0002: the entrypoint needs root to give `./data` to uid
  1000 and then becomes that user. A Dockerfile `USER` before that would break a fresh
  mount. `scripts/check-image.sh` checks in CI that the server has uid 1000.
- Keep the compatibility patch for `dir-compare` until its callers support the
  safe minimatch API directly. `@electron/asar` 4.x uses `glob` 14 and
  `minimatch` 11 natively, and the unused `electron-builder-squirrel-windows`
  edge is pruned. Packaging regression tests, Workbox build and `COPY patches/ patches/`
  are load-bearing. Do not remove patches/overrides merely because the original advisory is old.
- Keep full-SHA Action pins, checksum verification for downloaded actionlint,
  least-privilege job tokens, image SBOM and provenance. The jobs that can write packages or
  releases record where they connect to (`harden-runner`). Build-only jobs must not inherit
  release-writing tokens.
- A single maintainer's zero-human-approval PR policy is not independent human review.

## Dependency update policy

Dependabot covers npm, Cargo, GitHub Actions and the pinned Dockerfile bases. Minor/patch
updates and Action updates are grouped; major upgrades are reviewed separately.
The remaining deliberate ignores are Tailwind 3, TypeScript 6, per-package
`@types/node`, the exact-patched `uiohook-napi` and Node-image majors. Their
conditions live in `.github/dependabot.yml`.

Node 24 remains pinned pending a separate, measured next-LTS migration, not because
Node 26's October 2026 transition is still in the future. Do not silently upgrade
runtime/toolchain majors in a cleanup. Check dependency runtime APIs as well as
types; manifests' type versions are not runtime guarantees.

Closing one major-update PR is not a lasting ignore: a changed `from` version can
produce a new PR. Use a justified major-only ignore when deferring a migration;
do not suppress security patches wholesale. Keep the npm PR limit at 10 rather
than raising it to discover the backlog; use `pnpm outdated -r` to inventory.
The Caddy image in `docker-compose.yml` is pinned by hand; Dependabot's Dockerfile
ecosystem does not maintain Compose `image:` entries here.

## Maintainer checklist (one-time GitHub settings — NOT code)

The initial fork audit on 2026-11-09 found Pages disabled but two failed legacy
deployments/environment, no effective `master` protection, and native secret
scanning/push protection/security updates disabled. The following is the required
maintained configuration; validate actual API readback rather than inferring it
from this document or from a successful workflow.

| Setting | Required state / verification |
|---------|-------------------------------|
| Public repo / default branch | `bernardokcosta/veyvox`, repository ID 1431316690, public, `master` |
| GitHub Pages | Disabled; no residual `github-pages` deployments/environment |
| Native secrets | Secret scanning and push protection enabled |
| Dependabot | Alerts and automated security updates enabled; updates still use PR checks |
| Actions defaults | `default_workflow_permissions: read`; `can_approve_pull_request_reviews: false` |
| `master` policy | Active branch ruleset; PR required, zero human approvals, conversations resolved, branch up to date |
| Destructive/direct writes | No force-push/deletion/direct push; no bypass actors, including admins |
| Required checks | All six contexts below, bound to the correct GitHub integrations |
| Alert protection | CodeQL tool results required; new high/critical security alerts block merge |

Required contexts are `Build & test`, `Secret scan (gitleaks)`,
`Dependency scan (OSV-Scanner)`, `IaC/config scan (Trivy)` and
`License compliance scan (Trivy)` from GitHub Actions (app 15368), plus `CodeQL`
from GitHub Advanced Security (app 57789). Verify those identities on the actual
PR commit/merge analysis before enforcing them. Do not require a tag-only
publisher as a PR check.

Read back `/rules/branches/master` plus the full ruleset, repository
`security_and_analysis`, `/actions/permissions/workflow`,
`/vulnerability-alerts` and `/automated-security-fixes`. Check the actual candidate
SHA, check conclusions and CodeQL analysis separately. If a feature/API is
unavailable or a check fails, report the limitation; never use an admin bypass or
weaken protection for the cleanup PR. No independent human approval is required
while there is only one maintainer; that does not mean direct master pushes.

Optional provider validity checks are a
separate decision, not silently enabled here.
