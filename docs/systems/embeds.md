# Link previews, requests to other servers and GIF search

What the server shows about links in messages, how it asks other servers without letting a user
reach the private network, and how GIFs are searched.

## Link previews

- When a message is sent or edited, the server looks up its links in the background. The message is
  never delayed.
- The first 5 different `http(s)` links count. A link ends at white space or ``<>"{}|\^`[]``. A
  message that is a [sticker](uploads.md#stickers) has no links.
- Results are stored and sent as `embeds_resolved` or `dm_embeds_resolved` with the whole list of the
  message ([websocket.md](websocket.md)). Nothing is sent if there is nothing to show.
- An edit removes the previews at once and looks again. A lookup that is overtaken by an edit is
  thrown away.
- At most 16 messages are looked up at a time, because senders choose who is asked.
- Cards of incoming webhooks ([webhooks.md](webhooks.md)) are not looked up; nothing they name is
  fetched. They are repeated at the start of the list, since clients replace the whole list.

`Embed`: `id, messageId, dmMessageId, url, embedType, provider, title, description, image,
embedUrl, width, height, color, createdAt`, plus the extra fields of a webhook card.

| Link | `embedType` | Note |
|---|---|---|
| Ends in `jpg jpeg png gif webp avif` | `image` | Page not read |
| Ends in `mp3 ogg wav flac opus` / `mp4 webm mov` | `audio` / `video` | Page not read |
| YouTube (watch, `youtu.be`, shorts, embed, v) | `video`, `youtube` | `youtube-nocookie.com` player; thumbnail 480x360 |
| `vimeo.com/<number>` | `video`, `vimeo` | |
| `open.spotify.com` track, album, playlist | `rich`, `spotify` | |
| Answers with `image/*`, `video/*`, `audio/*` | that kind | |
| Anything else | `generic` | Dropped if the page has no title |

From a page: `og:title` or `<title>`, `og:description` or the description meta tag, `og:image`
(resolved against the page, `http(s)` only), `og:image:width` and `height`. Texts are cut at 2,000
characters. A page has 5 s and 512,000 bytes; a larger one gives nothing.

`embedUrl` is only ever one of the three players above. The app's content policy allows frames from
those hosts only, so a new provider has to be added in both places.

`GET /api/utils/metadata?url=` (signed in) returns `title, description, image, siteName, url,
contentType?, imageWidth?, imageHeight?`, or `{}`. 30 a minute per account.

## Sizes before loading

Server and client hold each other to this, so that messages do not jump:

- The server gives `width` and `height` as displayed (EXIF orientation applied) wherever it can:
  attachments ([uploads.md](uploads.md#media-processing)), image links (it reads the first 32 KiB,
  within 3 s), `og:image` sizes and the YouTube thumbnail.
- A client reserves that space before the picture loads. Without sizes it invents no aspect ratio
  (a guess gives bars around the picture); it uses a fixed layout or lets the picture size itself,
  and the message list keeps its place ([message-list.md](message-list.md)).

## Requests to other servers

Link previews, GIF search and web push use one client (`services/src/outbound/`). Users choose the
addresses, so:

- Only `http` and `https`, without user or password in the address.
- Every address a name resolves to must be public, and the connection goes to an address that was
  checked. One private address among public ones refuses the name. A later DNS change does not
  matter.
- Addresses written as numbers are checked too, in every spelling the URL parser accepts.
- Refused: loopback, unspecified, private, link-local (with cloud metadata), carrier NAT,
  multicast, documentation, benchmarking and reserved ranges; for IPv6 also unique local, site
  local and Teredo. IPv6 that stands for IPv4 (mapped, compatible, NAT64, 6to4) is judged by the
  IPv4.
- At most 5 redirects, each checked like the first address.
- No proxy from the environment, no reused connections.
- Callers set the time limit and read bodies up to a size limit, counted after unpacking.
- Web push sends a `POST`, follows no redirect and reads no answer body ([push.md](push.md)).

Requests for previews name themselves `VeyvoxBot/1.0`. Only tests may reach this machine. A container
needs `ca-certificates`.

## GIF search

Admins set the keys in the instance settings ([admin.md](admin.md)).

| Route | Answer |
|---|---|
| `GET /api/gif/enabled` | `{enabled, klipy, giphyApiKey}`, `no-store` |
| `GET /api/gif/trending?limit=&pos=` | `{results, next}` |
| `GET /api/gif/search?q=&limit=&pos=` | The same; empty `q` is `validation_failed` |

- All need sign-in. 30 searches a minute per account.
- The Klipy key stays on the server, which asks Klipy. GIPHY forbids that, so its key goes to
  signed-in clients, which ask GIPHY themselves.
- A result is `{id, title, previewUrl, url, width, height}`. `limit` is 1 to 50 (default 24).
  `next` is empty at the end.
- No key, no answer or an odd answer gives an empty list. The address holds the key, so it is never
  logged.

There is no image proxy: clients load preview pictures and GIFs from where they are.

## Where it is

| Path | What |
|---|---|
| `crates/services/src/embeds.rs`, `embeds/` | Lookup, links and players, page reading |
| `crates/services/src/outbound/` | The checked client |
| `crates/services/src/gifs.rs` | Klipy |
| `crates/server/src/http/previews.rs` | Routes |
| `crates/ui/src/talk/previews.rs` | Showing them |
| `crates/pages/src/fence.rs`, `frame.rs` | Which players may be shown, and what their frame may do |
