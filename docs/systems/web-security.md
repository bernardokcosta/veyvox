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
| `worker-src blob:` | the WebSocket keepalive worker made from a `Blob` (`hooks/useWebSocket.ts`); video compression (`mediabunny`) may do the same |
| `script-src 'wasm-unsafe-eval'` | noise suppression, a WebAssembly module (`audio/AudioManager.ts`). It does not allow `eval` |
| `frame-src` origins | YouTube, Vimeo and Spotify players. A new provider in `crates/services/src/embeds/links.rs` has to be added here too |
| `style-src 'unsafe-inline'` | `<style>` blocks added by the bundle and by libraries |

### Files people uploaded

`/api/uploads/*`, sticker pictures and game icons carry
`default-src 'none'; style-src 'unsafe-inline'; img-src 'self'` instead, so that a file opened as a
page can run and load nothing. A route that sets `Content-Security-Policy` owns it completely: the
general policy is not added.

### The meta policy

`packages/web/index.html` has a second, smaller policy, for a page that arrives without the header:

```
script-src 'self' 'wasm-unsafe-eval'; worker-src 'self' blob:; object-src 'none'; base-uri 'self'
```

- It enforces at once, and a browser applies both policies: what either forbids is forbidden. So it
  holds only what never changes. No `connect-src`, `img-src`, `media-src` or `frame-src`; a stale
  copy would block what the header allows. No `frame-ancestors`, `report-uri` or `sandbox`, which a
  meta tag ignores.
- `worker-src` must be in it: without it the fallback is `script-src`, which has no `blob:`.
- `vite dev` adds `'unsafe-inline'` to `script-src` (`src/build/devCsp.ts`), because the React
  plugin injects an inline script. Check a change to the tag with the dev server and with a build,
  in a real browser.
- `packages/web/src/index-html.test.ts` checks the tag.

### Checking a change

Violations arrive at `/api/csp-report` ([diagnostics.md](diagnostics.md)). Silence is not proof:
headless browsers may send no reports, and scripts run through browser developer tools are not
subject to the policy. Use a normal browser and watch its console.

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
authentication. **Whoever adds a cookie has to redo this section first.** It is what lets a desktop
or phone client on another origin use the server.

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
| `packages/web/index.html`, `packages/web/src/build/devCsp.ts` | the meta policy |
