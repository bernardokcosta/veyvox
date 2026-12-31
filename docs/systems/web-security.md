# Web security: CSP, CORS, headers, client address

What the server tells browsers about its answers, and whose word it takes for where a request comes
from. Link previews that the server fetches itself have their own protection against reaching
private networks ([embeds.md](embeds.md)).

## Content Security Policy

One fixed, enforcing policy (`CONTENT_POLICY` in `crates/server/src/http/headers.rs`), sent with
every answer that has none of its own, together with `Reporting-Endpoints: csp="/api/csp-report"`.

```
default-src 'self'; script-src 'self' 'wasm-unsafe-eval'; style-src 'self' 'unsafe-inline';
img-src 'self' data: blob: https: http:; media-src 'self' data: blob: https: http:;
font-src 'self' data:; connect-src 'self' https: http: wss: ws: blob: data:;
worker-src 'self' blob:; child-src 'self' blob:;
frame-src 'self' https://www.youtube-nocookie.com https://player.vimeo.com https://open.spotify.com;
manifest-src 'self'; object-src 'none'; base-uri 'self'; form-action 'self';
frame-ancestors 'none'; report-uri /api/csp-report; report-to csp
```

`img-src`, `media-src` and `connect-src` are open on purpose: messages show media from any site. Do
not "tighten" them. What protects is `script-src` (no inline script, no `eval`, no other host),
`object-src`, `base-uri`, `form-action` and `frame-ancestors`.

Some directives keep a feature alive, and removing one breaks it silently:

| Directive | Needed by |
|---|---|
| `script-src 'wasm-unsafe-eval'` | the page itself, which is WebAssembly, and the sound of calls (`crates/worklet`). It does not allow `eval` |
| `worker-src 'self'` | `sw.js`, `push-sw.js`, and the worker of a game, which runs the page's own program |
| `frame-src` origins | YouTube, Vimeo and Spotify players. A new provider in `crates/services/src/embeds/links.rs` has to be added here and in `PLAYERS` in `crates/pages/src/fence.rs`; tests compare them |
| `style-src 'unsafe-inline'` | places and sizes that the page writes into `style` attributes |

`blob:` in `worker-src` and `child-src` is from the page before this one, which made workers from a `Blob`.
Nothing in the page of today does.

### Files people uploaded

`/api/uploads/*`, sticker pictures and game icons carry
`default-src 'none'; style-src 'unsafe-inline'; img-src 'self'` instead, so that a file opened as a
page can run and load nothing. A route that sets `Content-Security-Policy` owns it completely: the
general policy is not added.

### The meta policy

`crates/web/page/index.html` has a second, smaller policy, for a page that arrives without the header:

```
script-src 'self' 'wasm-unsafe-eval'; worker-src 'self' blob:; object-src 'none'; base-uri 'self'
```

- It enforces at once, and a browser applies both policies: what either forbids is forbidden. So it
  holds only what never changes. No `connect-src`, `img-src`, `media-src` or `frame-src`; a stale
  copy would block what the header allows. No `frame-ancestors`, `report-uri` or `sandbox`, which a
  meta tag ignores.
- No script is written into the page. What has to happen before the program is there is in
  `crates/web/page/start.js`.
- No test looks at the tag. Check a change to it in a real browser.

### Games and players in the apps

The app for computers and the Android app put a page of their own around a game or player. It has a policy
of its own with a nonce (`crates/pages/src/own.rs`), and `crates/pages/src/fence.rs` says what may load and
where a page may go. A game has the policy that the server sends with its files, as in a browser
([games-platform.md](games-platform.md#security)).

### Checking a change

Violations arrive at `/api/csp-report` ([diagnostics.md](diagnostics.md)). Silence is not proof:
headless browsers may send no reports, and scripts run through browser developer tools are not
subject to the policy. Use a normal browser and watch its console.

## How the page is delivered

`crates/server/src/http/web.rs` serves the folder `VEYVOX_WEB_DIR`, which `veyvox-page` made, and the page
for every other path outside `/api`.

- Files below `/assets/` have a name that changes with what is in them, and are `immutable`. Everything else
  is `private, no-cache`: the browser asks each time and usually hears "not modified". It is `private` so
  that a proxy such as Cloudflare neither keeps it nor lets browsers keep it for hours.
- A file has a `.br` and a `.gz` beside it, which are sent to browsers that take them.

`crates/web/page/sw.js` keeps the page in the browser, so that it opens without a network. It keeps
the program, its style and the texts of the languages in use and English. It never answers anything below
`/api`, `/ws` or `/uploads`, and it does not keep an HTML answer in the place of a program.

**Whoever opens the page gets the newest version**: `sw.js` asks the server for it first, and shows the one it
keeps if there is no good answer within 2 seconds. A page that stays open looks for a new version every minute
(`crates/web/src/browser/renewal.rs`). It waits until no tab of this browser is in a call, takes over, and the
pages that are older load again. The page from before 1.19.0-beta-3 is replaced without waiting for it, as it
may not run with a newer server. A page that cannot talk to its server any more says so, and gets the new
version when somebody presses the button.

## Other headers

| Header | Value |
|---|---|
| `X-Content-Type-Options` | `nosniff` |
| `X-Frame-Options` | `DENY` |
| `Referrer-Policy` | `strict-origin-when-cross-origin` |
| `Cross-Origin-Opener-Policy` | `same-origin` |
| `Cross-Origin-Resource-Policy` | `cross-origin`: public files may be shown by clients on other origins |
| `Origin-Agent-Cluster` | `?1` |
| `X-DNS-Prefetch-Control` | `off` |
| `X-Download-Options` | `noopen` |
| `X-Permitted-Cross-Domain-Policies` | `none` |
| `X-XSS-Protection` | `0` |

`Cross-Origin-Embedder-Policy` is not sent: it would ask every outside picture for a header.

`Strict-Transport-Security` is not sent either. Only whoever ends TLS knows that HTTPS is in use:
the bundled [Caddyfile](../../Caddyfile) sets it. Behind your own proxy or tunnel, set it there. Do
not add a CSP in the proxy: two policies both apply, and a copy would go stale.

## CORS

Any origin may ask (`Access-Control-Allow-Origin: *`), request headers are mirrored, and
credentials are never allowed. Exposed: `retry-after`, `location` and the `tus-*` and `upload-*`
headers of uploads.

This looks loose and is safe for one reason: a browser attaches nothing by itself. Sign-in is a
token in the `Authorization` header that our own client adds; there are no cookies and no HTTP
authentication. **Whoever adds a cookie has to redo this section first.** It is what lets a page on
another origin use the server. The apps are no pages, so nothing of this holds for them.

## Client address behind proxies

Limits for people who are not signed in count by address, so where it comes from matters.

| Variable | Meaning |
|---|---|
| `TRUSTED_PROXY_HOPS` | how many proxies in front are believed: 0-4, default 1 |
| `TRUSTED_PROXY_ADDRESSES` | optional IPs or CIDRs; a hop is believed only if its address is in them |

The server walks `X-Forwarded-For` from the right, one entry per trusted hop, so entries a client
invented stay further left and are ignored. An entry that is no address ends the walk. A wrong value
of either variable stops the start; a blank one is the default. The cap of 4 is there so that a
typo (11 for 1) cannot trust the whole header. IPv6 addresses count by /64.

| In front of the server | Setting |
|---|---|
| bundled Caddy, a tunnel, or one proxy that appends or overwrites | 1 |
| nothing | 0 |
| a CDN in front of a proxy that appends | 2 |
| a CDN in front of the bundled Caddy | give Caddy `trusted_proxies` first, then 2; the number alone does nothing |

Too low makes many clients share one limit. Too high lets a client choose its address. Do not use 0
behind a proxy: everybody would be the proxy.

The address is used for the general limit of each kind of path (API, files, uploads, socket,
health), for public requests, sign-in, sign-up, name and invite lookups, webhooks and reports
([api.md](api.md), rate limits). After sign-in, limits count by account. Diagnostics keep no
addresses. `X-Forwarded-Proto` and `X-Forwarded-Host` are not read: links use `PUBLIC_ORIGIN`
([deployment.md](deployment.md)).

## Where it is

| Path | What |
|---|---|
| `crates/server/src/http/headers.rs` | policy, security headers, CORS |
| `crates/server/src/http/files.rs` | the policy of uploaded files |
| `crates/server/src/http/client_address.rs` | trusted proxies |
| `crates/server/src/http/limits.rs` | the limits |
| `crates/server/src/http/web.rs` | the page, and how long a browser keeps it |
| `crates/web/page/index.html` | the meta policy |
| `crates/web/page/sw.js`, `crates/web/src/browser/renewal.rs` | the copy in the browser, and new versions |
