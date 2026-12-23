# Embed & Link Preview System

Source files:
- `packages/server/src/utils/embedClassifier.ts` — URL classification and provider detection
- `packages/server/src/utils/embedResolver.ts` — URL extraction, embed resolution pipeline, DB persistence, batch fetching
- `packages/server/src/utils/metadataFetcher.ts` — OpenGraph/HTML metadata scraping with htmlparser2
- `packages/server/src/utils/ssrf.ts` — SSRF protection (URL validation, DNS resolution, per-hop redirect re-validation)
- `packages/server/src/utils/safeFetchTransport.ts` — private pinned Node HTTP(S) adapter and bounded streaming decompression
- `packages/server/src/utils/ipClass.ts` (address classification: parses an IPv4, IPv6 or IPv4-mapped IPv6 address and reports which range it falls in)
- `packages/web/src/components/chat/EmbedRenderer.tsx` — Client-side embed routing by type
- `packages/web/src/components/chat/embeds/GenericEmbed.tsx` — Generic link preview card
- `packages/web/src/components/chat/embeds/ImageEmbed.tsx` — Direct image embed with lightbox
- `packages/web/src/components/chat/embeds/RichEmbed.tsx` — Rich iframe embed (Spotify)
- `packages/web/src/components/chat/embeds/VideoEmbed.tsx` — Video embed (YouTube, Vimeo, direct)
- `packages/web/src/components/chat/embeds/WebhookEmbed.tsx` — Card supplied by an incoming webhook
- `packages/shared/src/types.ts` — `Embed`, `EmbedType`, `EmbedProvider` type definitions

---

## Type Definitions

```typescript
type EmbedType = 'generic' | 'video' | 'image' | 'audio' | 'rich' | 'webhook';
type EmbedProvider = 'youtube' | 'vimeo' | 'spotify';

interface Embed {
  id: string;               // Snowflake
  messageId: string | null;   // FK -> messages.id (space messages)
  dmMessageId: string | null; // FK -> dm_messages.id (DMs)
  url: string;               // Original URL from message content
  embedType: EmbedType;
  provider: EmbedProvider | null;
  title: string | null;
  description: string | null;
  image: string | null;      // Thumbnail / og:image URL
  embedUrl: string | null;   // iframe-safe embed URL
  width: number | null;      // Image/thumbnail pixel width
  height: number | null;     // Image/thumbnail pixel height
  color: string | null;      // '#rrggbb' of a webhook's card, else null
  createdAt: number;         // Epoch ms
  author?: string;           // These four on a webhook's card only
  footer?: string;
  thumbnail?: string;
  fields?: { name: string; value: string; inline: boolean }[];
}
```

DB schema: see `embeds` table in [database.md](database.md). The pipeline sets exactly one of `messageId`/`dmMessageId`.

**Webhook cards.** An embed of type `webhook` is supplied by an incoming webhook ([webhooks.md](webhooks.md)), not resolved from a link. It is stored in `webhook_messages.embeds`, never in `embeds`, and comes before the message's link previews. The pipeline below does not touch it: the server fetches none of its URLs. `resolveEmbeds` takes the cards of the message and repeats them in `embeds_resolved`, since clients replace the whole list.

---

## Pipeline Overview

```
Message created/edited
  -> extractUrls(content)         // regex, dedupe, limit 5
  -> for each URL:
       classifyUrl(url)           // extension match or provider detection
       fetchUrlMetadata(url)      // if needsMetadataFetch (SSRF-validated)
       probeRemoteImageDimensions // if image with unknown dimensions
       INSERT into embeds table
  -> broadcast embeds_resolved / dm_embeds_resolved via WebSocket
```

---

## 1. URL Extraction

`embedResolver.ts:extractUrls()`

**Regex:** `https?:\/\/[^\s<>"{}|\\^`[\]]+`

- Matches `http://` and `https://` URLs in message content
- Deduplicates while preserving order (first occurrence wins)
- **Limit:** 5 URLs per message (`MAX_EMBEDS_PER_MESSAGE = 5`)
- Returns empty array for null/empty content

---

## 2. URL Classification

`embedClassifier.ts:classifyUrl()`

Classification runs in two phases: extension matching (no URL parsing needed), then provider matching (requires valid `URL` object).

### Phase 1 — Direct Media Extensions

Regex-based, checked before URL parsing. These skip metadata fetch entirely.

| Pattern | EmbedType | Provider | needsMetadataFetch |
|---------|-----------|----------|--------------------|
| `.jpg`, `.jpeg`, `.png`, `.gif`, `.webp`, `.avif` | `image` | null | false |
| `.mp3`, `.ogg`, `.wav`, `.flac`, `.opus` | `audio` | null | false |
| `.mp4`, `.webm`, `.mov` | `video` | null | false |

Extension matching is case-insensitive and tolerates query strings (`(\?.*)?$`).

### Phase 2 — Provider Matching

Requires successful `new URL()` parsing. Hostname normalized by stripping `www.` prefix.

#### YouTube

Hosts: `youtube.com`, `m.youtube.com`, `youtu.be`

Supported URL patterns via `extractYouTubeId()`:
| Pattern | Example |
|---------|---------|
| `/watch?v=ID` | `youtube.com/watch?v=dQw4w9WgXcQ` |
| `/shorts/ID` | `youtube.com/shorts/dQw4w9WgXcQ` |
| `/embed/ID` | `youtube.com/embed/dQw4w9WgXcQ` |
| `/v/ID` (legacy) | `youtube.com/v/dQw4w9WgXcQ` |
| Short link | `youtu.be/dQw4w9WgXcQ` |

Video ID regex: `[A-Za-z0-9_-]+`

Result: `embedType: 'video'`, `provider: 'youtube'`, `embedUrl: https://www.youtube-nocookie.com/embed/{videoId}`, `needsMetadataFetch: true`

Privacy: Uses `youtube-nocookie.com` domain for embed iframes.

#### Vimeo

Host: `vimeo.com`

Pattern: `vimeo.com/{numericId}` (regex: `/^\/(\d+)/`)

Result: `embedType: 'video'`, `provider: 'vimeo'`, `embedUrl: https://player.vimeo.com/video/{id}`, `needsMetadataFetch: true`

#### Spotify

Host: `open.spotify.com`

Pattern: `open.spotify.com/{type}/{id}` where type is `track`, `album`, or `playlist`, id is `[A-Za-z0-9]+`

Result: `embedType: 'rich'`, `provider: 'spotify'`, `embedUrl: https://open.spotify.com/embed/{type}/{id}`, `needsMetadataFetch: true`

#### Fallthrough

Any URL that does not match a provider: `embedType: 'generic'`, `provider: null`, `embedUrl: null`, `needsMetadataFetch: true`

Invalid URLs (fail `new URL()` parsing): same as fallthrough.

---

## 3. SSRF Protection

`ssrf.ts:validateExternalUrl()` and `ssrf.ts:safeFetch()`

Metadata and image probes use `safeFetch()`, and so do the game manifest and
bundle downloads ([games-platform.md](games-platform.md)). `validateExternalUrl()`
only validates; `safeFetch` and `safePost` (web push delivery) pass their
validated destination to the private adapter. `safePost` accepts `https:` only,
follows no redirect and does not read the answer.

### Validation Steps

1. **URL parsing** — `new URL(url)` must succeed
2. **Scheme check** — only `http:` and `https:` allowed
3. **Credentials/DNS** — embedded username/password is refused. Hostnames resolve
   with `dns.promises.lookup(hostname, { all: true })`; IP literals are classified
   directly without DNS.
4. **Address check** — every returned A/AAAA address must have a valid matching
   family and be publicly routable. Mixed unsafe answer sets are refused.
5. **Connection pin** — the first validated address alone is returned by the
   socket's custom lookup, with `autoSelectFamily: false` and `agent: false`.
   The logical hostname/port remains the Host and TLS certificate identity/SNI;
   default certificate verification is never disabled.

Literal IPv6 brackets are stripped for classification and connection identity,
not handed to a DNS resolver. Valid public IPv4/IPv6 literals remain supported.

### Blocked IP Ranges

`ssrf.ts:isPrivateIp()` is a thin wrapper: it calls `classifyAddress()`
(`utils/ipClass.ts`) and reports true for anything that does not come back
`public`. The classifier parses the address into octets or 16-bit groups and
tests range membership, so a range's boundaries are exact rather than whatever
a string prefix happens to cover.

`classifyAddress()` returns one of `public`, `loopback`, `private`,
`link-local`, `cgnat`, `unspecified`, `multicast` or `reserved`. Only `public`
is allowed out.

| Range | Class | Description |
|-------|-------|-------------|
| `127.0.0.0/8` | `loopback` | Loopback, the whole /8 |
| `0.0.0.0` | `unspecified` | Binds every interface |
| `0.0.0.0/8` (rest) | `reserved` | This-network |
| `10.0.0.0/8` | `private` | RFC 1918 |
| `172.16.0.0/12` | `private` | RFC 1918, 172.16 through 172.31 inclusive and nothing either side of it |
| `192.168.0.0/16` | `private` | RFC 1918 |
| `169.254.0.0/16` | `link-local` | Includes the cloud instance-metadata address |
| `100.64.0.0/10` | `cgnat` | RFC 6598 carrier-grade NAT |
| `192.0.0.0/24`, `192.0.2.0/24`, `198.18.0.0/15`, `198.51.100.0/24`, `203.0.113.0/24` | `reserved` | Protocol assignments, benchmarking, TEST-NET-1/2/3 |
| `224.0.0.0/4` | `multicast` | RFC 5771 |
| `240.0.0.0/4` | `reserved` | Includes the broadcast address |
| `::` | `unspecified` | Reaches loopback on most stacks |
| `::1` | `loopback` | IPv6 loopback |
| `fc00::/7` | `private` | Unique local, `fc` and `fd` |
| `fe80::/10` | `link-local` | The full /10, `fe80` through `febf` |
| `ff00::/8` | `multicast` | |

**IPv4-mapped IPv6** is unwrapped to its IPv4 form before classification, in
both spellings: the hex form `::ffff:7f00:1` that the WHATWG URL parser emits
and the dotted form `::ffff:127.0.0.1` that glibc's `inet_ntop` emits. Which
one arrives depends on the resolution path, so both are handled. A mapped
address that unwraps to a public IPv4 stays `public`.

**Fail-closed.** Anything the classifier cannot parse (an empty string, a
malformed address, an out-of-range octet) returns `reserved`, never `public`.
A classifier that answers "public" when it does not understand its input is
worse than none at all, because callers read `public` as permission.

### Redirect Handling

`safeFetch()` follows 301/302/303/307/308 redirects manually, at most five.
Every prior body is canceled before validating the next URL/address. Cross-origin
redirects forward only public preview headers (Accept, Accept-Language,
Accept-Encoding, User-Agent and Range), never authorization, cookies or API-key
headers.

One 5,000ms default lifetime covers resolution, all redirects, headers and body;
caller abort remains effective throughout. `safeFetch` allows GET/HEAD
only. Unsupported request options, bodies and host/connection override headers
are refused, not silently ignored. Response streaming preserves backpressure;
gzip, zlib-deflate and Brotli have independent **512,000-byte wire and decoded
caps** by default. A caller may set other limits with `timeoutMs` and `maxBytes`,
as the game downloads do. Invalid encoding/status, abort, byte overflow or body cancellation closes
the source/decoder/request, rather than leaving a socket running. Decoded responses
omit their stale Content-Encoding/Content-Length; HEAD/204/205/304 have no body.

The socket is pinned; subsequent DNS changes cannot select another destination.
All-address validation deliberately refuses mixed public/private DNS sets, and a
connection failure on the selected pin does not fall back to an unvalidated one.
Tests substitute only the private connector for disposable loopback recorders.
`allowLoopbackDev`, which the game downloads use, admits loopback addresses and is
ignored with `NODE_ENV=production`. TLS option/hostname preservation and
certificate-error propagation are tested; this is not an OS trust-store test.

---

## 4. Metadata Fetching

`metadataFetcher.ts:fetchUrlMetadata()`

### Flow

1. `safeFetch(url)` — SSRF-validated fetch (initial URL + every redirect hop); throws on block, caught to return `null`
2. Request sent with `User-Agent: BackspaceBot/1.0`, 5-second timeout via `AbortController`
3. **Content-Type detection** — if response is `image/*`, `video/*`, or `audio/*`, returns early with `contentType` field set (no HTML parsing)
4. **Size guard** — rejects responses with `Content-Length > 512KB`
5. **Stream-read with hard limit** — accepts at most 512,000 complete decoded
   bytes; overflow returns `null`, not a partially parsed preview. The 5s controller
   stays active through consumption. Every early return cancels its body/reader.
6. **HTML parsing** via the htmlparser2 streaming parser

### Metadata Extraction

Parsed from HTML using htmlparser2 with the following priority:

| Field | Primary Source | Fallback |
|-------|---------------|----------|
| `title` | `og:title` | `<title>` element |
| `description` | `og:description` | `<meta name="description">` |
| `image` | `og:image` | none |
| `siteName` | `og:site_name` | none |
| `imageWidth` | `og:image:width` | none |
| `imageHeight` | `og:image:height` | none |

`imageWidth`/`imageHeight` are only included when they parse as finite positive integers.

### Return Type

```typescript
interface UrlMetadata {
  title: string | null;
  description: string | null;
  image: string | null;
  siteName: string | null;
  url: string;
  contentType?: string;     // Set only for direct media (image/video/audio)
  imageWidth?: number;      // From og:image:width (HTML pages only)
  imageHeight?: number;     // From og:image:height (HTML pages only)
}
```

---

## 5. Embed Resolution

`embedResolver.ts:resolveEmbeds()`

Main pipeline function. Iterates over extracted URLs, resolves each independently (one URL failure does not block others).

A complete canonical `sticker:<absolute asset URL>` value returns no embeds (`extractUrls` checks `stickerUrl` first): `StickerMessage` renders that asset directly, so it must not also be unfurled as an image embed. Other content keeps the normal extraction path. An instance older than this check does unfurl a sticker sent to a space it hosts, so the client also draws no embeds for a sticker message. Token grammar: [uploads.md](uploads.md#14-personal-stickers).

### Per-URL Resolution Logic

```
classify URL
  |
  |-- image (by extension)?
  |     -> set image = url, skip metadata fetch
  |
  |-- needsMetadataFetch?
  |     -> fetchUrlMetadata(url)
  |     -> if metadata.contentType is media -> override embedType, set image = url
  |     -> else -> extract title/description/image/dimensions from OG metadata
  |     -> if generic + no title -> skip URL (no embed created)
  |
  |-- YouTube provider?
  |     -> set fallback thumbnail: https://img.youtube.com/vi/{id}/hqdefault.jpg
  |     -> set fallback dimensions: 480x360
  |
  |-- image with unknown dimensions?
  |     -> probeRemoteImageDimensions(image)
  |
  -> INSERT embed row into DB
```

### Content-Type Override

When `fetchUrlMetadata` returns a `contentType` field (indicating the URL points directly to a media file rather than an HTML page), the classifier's `embedType` is overridden:

| Content-Type prefix | Override to |
|---------------------|-------------|
| `image/` | `image` (+ sets `image = url`) |
| `video/` | `video` |
| `audio/` | `audio` |

When Content-Type is detected as media, OG metadata fields (title, description, image) are ignored.

### YouTube Thumbnail Fallback

For YouTube URLs, before metadata fetch, a predictable thumbnail URL is pre-populated:
- URL: `https://img.youtube.com/vi/{videoId}/hqdefault.jpg`
- Dimensions: 480x360 (hardcoded, matches hqdefault.jpg)

If the metadata fetch returns an `og:image`, it replaces this fallback for `image`. OG dimensions only populate `width`/`height` when they are still null, so the hardcoded 480x360 persists either way.

### Generic Embed Skip Rule

If `effectiveEmbedType` remains `generic` after metadata fetch and no `title` was extracted, the URL is silently skipped — no embed row is created.

### DB Insertion

Each embed gets a unique Snowflake ID. The `messageId` / `dmMessageId` field is set based on the `isDm` flag. All inserts are synchronous (Drizzle `.run()`).

---

## 6. Image Dimension Probing

`embedResolver.ts:probeRemoteImageDimensions()`

Used for direct image URLs where dimensions are unknown (not provided by OG tags or provider defaults).

### Mechanism

1. **SSRF-validated fetch** — `safeFetch(url)` validates the URL and every redirect hop; a block throws and is caught to return `null`
2. **Range request** — fetches first 32KB (`PROBE_BYTES = 32_768`) with header `Range: bytes=0-32767`
3. **Timeout** — 3-second abort (`PROBE_TIMEOUT_MS = 3_000`)
4. **Graceful body read** — copies at most `PROBE_BYTES` before retention/Sharp,
   including when the server ignores Range and emits one oversized chunk, then
   cancels/releases the reader. The 3s controller covers headers and body; rejected
   responses are canceled too.
5. **Dimension extraction** — passes buffer to `sharp(buffer).metadata()`, returns the oriented `autoOrient` `{width, height}` (EXIF `Orientation` applied, as the browser renders it) if both are positive integers. A JPEG whose EXIF block runs past 32KB has no frame header in the buffer, so the probe returns `null` and the image renders unsized

### Headers

```
User-Agent: BackspaceBot/1.0
Accept: image/*
Range: bytes=0-32767
```

### Response Handling

- Accepts HTTP `200` (server ignored Range) or `206` (partial content)
- Any other status returns `null`
- If the server returns more than 32KB (ignored Range header), only the first 32KB is read
- All failures (network, timeout, unrecognized format, SSRF) silently return `null`

---

## 7. WebSocket Events

### Broadcast Delivery

After all embeds for a message are resolved, a single event is broadcast:

| Context | Event Type | Delivery | Fields |
|---------|-----------|----------|--------|
| Space channel | `embeds_resolved` | `connectionManager.sendToChannel(spaceId, channelId, ...)` | `messageId`, `channelId`, `embeds[]` |
| DM | `dm_embeds_resolved` | `connectionManager.sendToDmMembers(channelId, ...)` | `messageId`, `dmChannelId`, `embeds[]` |

If no embeds were resolved (all URLs skipped or failed), no event is broadcast.

### Client-Side Handling

`useWebSocket.ts` handles both events by patching the message in `useChatStore`:
1. Finds the message among the loaded messages of the channel/DM, or among those held for a detached window
2. Replaces its `embeds` array through `updateMessage`; an unknown `messageId` is ignored

---

## 8. Edit Re-resolution

When a message is edited, embeds are re-resolved via a **delete-then-resolve** pattern (not using `reResolveEmbeds` — that function exists but is currently unused).

### Edit Flow (identical for REST and WebSocket handlers)

1. Update message content in DB
2. **Synchronous delete** — `DELETE FROM embeds WHERE messageId = ?` (or `dmMessageId`)
3. Broadcast `message_updated` / `dm_message_updated` with empty `embeds[]`
4. **Asynchronous re-resolve** — `setImmediate(() => resolveEmbeds(...).catch(() => {}))` runs the full pipeline
5. New embeds arrive via `embeds_resolved` / `dm_embeds_resolved` event

This two-phase approach ensures the edit broadcast is immediate (with stale embeds removed), while new embeds arrive shortly after via a separate event.

### Callsites

| Handler | File | How |
|---------|------|------|
| REST `PATCH /api/messages/:id` | `routes/messages.ts` | Inline delete + `setImmediate(resolveEmbeds)` |
| WS `message_edit` | `ws/events.ts` | Inline delete + `setImmediate(resolveEmbeds)` |
| REST `PATCH /api/dm/messages/:id` | `routes/dm.ts` | Inline delete + `setImmediate(resolveEmbeds)` |
| WS `dm_message_edit` | `ws/events.ts` | Inline delete + `setImmediate(resolveEmbeds)` |

---

## 9. Batch Fetching

Two functions load embeds for message lists (used when fetching message history):

| Function | Filters by | Returns |
|----------|-----------|---------|
| `fetchEmbedsForMessages(messageIds[])` | `embeds.messageId IN (...)` | `Map<messageId, embedRow[]>` |
| `fetchDmEmbedsForMessages(dmMessageIds[])` | `embeds.dmMessageId IN (...)` | `Map<dmMessageId, embedRow[]>` |

`embedRowToEmbed()` converts a DB row to the shared `Embed` type (maps nulls, casts enum strings).

---

## 10. Client Rendering

`EmbedRenderer` dispatches by `embed.embedType`:

```
EmbedRenderer
  |-- 'video'   -> VideoEmbed
  |-- 'image'   -> ImageEmbed
  |-- 'audio'   -> inline <audio> element
  |-- 'rich'    -> RichEmbed
  |-- 'webhook' -> WebhookEmbed
  |-- 'generic' -> GenericEmbed (default)
```

### VideoEmbed

Two modes based on whether a provider is present:

**Direct video** (`!provider && !embedUrl`):
- Renders `<video>` element with `controls`, `preload="none"`, 16:9 aspect ratio

**Provider iframe** (YouTube/Vimeo):
- Initial state: thumbnail image with play button overlay (glass-bubble style)
- On click: replaces with `<iframe>` loading `embedUrl?autoplay=1&origin={window.location.origin}`
- iframe permissions: `accelerometer; autoplay; clipboard-write; encrypted-media; gyroscope; picture-in-picture; web-share`, `allowFullScreen`
- Footer shows capitalized provider name and linked title

### ImageEmbed

- When `embed.width && embed.height` are populated: wraps the `<img>` in a sized container with `style={{ aspectRatio: ${width}/${height}, maxWidth: Math.min(width, 400), maxHeight: 300 }}` (mirrors the image attachment in `AttachmentRenderer.tsx`). Eliminates layout shift on image load.
- When dimensions are null: no wrapper sizing, no fallback aspect-ratio. Inner `<img>` renders within `max-w-[400px]`, `max-h-[300px]`. The absent fallback is deliberate — see the *Dimension reservation contract* section below.
- Inner `<img>`: `object-contain`, `loading="lazy"`, `referrerPolicy="no-referrer"`.
- Image source: `embed.image ?? embed.url`.
- Click opens image preview lightbox via `useOpenImagePreview()` (`chat/messageImagePreview`).

### RichEmbed (Spotify)

Click-to-load pattern (no auto-loading of third-party iframes):

**Unloaded state** (default):
- Shows thumbnail, provider label, title, description, "Click to load" prompt
- Entire card is a `<button>` that triggers load

**Loaded state**:
- Renders `<iframe>` with `sandbox="allow-scripts allow-same-origin allow-popups"`
- iframe permissions: `autoplay; clipboard-write; encrypted-media; fullscreen; picture-in-picture`

Height determination via `getIframeHeight()`:
1. `embed.height` if set
2. `PROVIDER_HEIGHTS[provider]` — currently only `spotify: 152`
3. Default: `200`

### GenericEmbed

- Returns `null` if no `embed.title` (no-op render)
- Shows provider name (from `embed.provider` or parsed hostname), linked title, description (3-line clamp)
- If `embed.image` exists: 80x80 thumbnail on the right side

### AudioEmbed (inline in EmbedRenderer)

- Shows linked title (if present) + native `<audio>` element with `controls`, `preload="metadata"`
- Max width 400px, left border accent

### WebhookEmbed
A card up to 520px wide with the sender's colour on its left edge: author, title (a link when it has a URL), description, fields (three columns on desktop when inline, one on phones), image, footer, and a thumbnail at the right. Description and field values are markdown.

### Common Styling

Embed cards share (`ImageEmbed` and direct video have no card background):
- `max-w-[400px]` constraint (`WebhookEmbed` 520px)
- `mt-2` top margin (spacing from message content)
- `bg-surface-channel` background (matte surface tier)
- `rounded-[4px]` or `rounded-lg` corners
- `referrerPolicy="no-referrer"` on all images

---

## Dimension reservation contract

Embed renderers and the embed resolver share a bidirectional contract to prevent layout shift in the message list when embeds load.

**Server side.** `resolveEmbeds` in `packages/server/src/utils/embedResolver.ts` MUST attempt to populate `embeds.width` and `embeds.height` for every `image`-type embed it produces. The two paths are:
- `og:image:width` / `og:image:height` extracted from HTML metadata when the URL points at an HTML page with an OG image (`metadataFetcher.ts`, then `resolveEmbeds`).
- `probeRemoteImageDimensions` for direct image URLs and for URLs whose Content-Type is `image/*`. The probe sends a `Range: bytes=0-32767` request and reads dimensions from the partial buffer via `sharp(buffer).metadata()`.

YouTube uses hardcoded 480×360 for `hqdefault.jpg`. Vimeo uses OG dimensions from the metadata fetch.

**Client side.** Every embed renderer whose output contains an image, iframe, or video MUST reserve dimensions when they are known. The reference pattern is the image attachment in `packages/web/src/components/chat/AttachmentRenderer.tsx` — wrap the media in a sized container with `style={{ aspectRatio: ${width}/${height}, maxWidth: ..., maxHeight: ... }}` (inline style, not Tailwind, because `maxWidth` is a runtime value).

When dimensions are not populated (probe failed, no OG tags, non-image type), the renderer must NOT apply a fallback `aspect-ratio` with a default ratio (e.g. 4/3). A fallback wrapper produces visible letterbox bars on content whose true ratio differs. Renderers without dimensions must use either a structurally fixed layout (iframe with hardcoded height, fixed-size thumbnail) or render unsized; the message list's anchoring model re-applies its anchor on every size change and media load, which absorbs residual shift. See `docs/systems/message-list.md`, "Anchoring model".

**Why bidirectional.** If only the server populates dims but the client ignores them, the database fills with unused data and embeds shift on load as they arrive. If only the client reserves but the server doesn't populate, every embed falls into the unreserved branch and the contract has no effect. Both halves are required.

---

## 11. Utility Endpoint

`GET /api/utils/metadata?url=` (auth required)

Exposes `fetchUrlMetadata()` directly as a REST endpoint. Returns the `UrlMetadata` object, or `{}` if fetch fails. This is independent of the embed pipeline and can be used for ad-hoc URL previews.

---

## Constants Summary

| Constant | Value | Location |
|----------|-------|----------|
| `MAX_EMBEDS_PER_MESSAGE` | 5 | `embedResolver.ts` |
| `PROBE_BYTES` | 32,768 (32KB) | `embedResolver.ts` |
| `PROBE_TIMEOUT_MS` | 3,000ms | `embedResolver.ts` |
| Metadata fetch timeout | 5,000ms | `metadataFetcher.ts` |
| HTML body size limit | 512,000 bytes (512KB) | `metadataFetcher.ts` |
| User-Agent | `BackspaceBot/1.0` | both fetchers |
| Spotify iframe height | 152px | `RichEmbed.tsx` |
| Default rich iframe height | 200px | `RichEmbed.tsx` |
| YouTube thumbnail dimensions | 480x360 | `embedResolver.ts` |
