# Incoming webhooks

A webhook is a secret URL that lets another program post into one text channel. It has no account
and reads nothing. Use a [bot](bots.md) to read, answer, react or join voice.

## Rules

- The URL is the whole credential. Anyone who has it can post. It is shown only when the webhook is
  created or rotated; the server stores a hash.
- A webhook posts on behalf of its **issuer**, whoever created or last rotated it. Delivery works
  only while the issuer exists and has VIEW_CHANNEL, MANAGE_WEBHOOKS and SEND_MESSAGES there.
  Otherwise posts are refused (`forbidden`) and the list shows `active: false`. Rotating takes the
  webhook over.
- Nobody can edit a webhook's message. MANAGE_MESSAGES deletes it; pins, reactions and search work.
  Messages keep the name and avatar they were sent with after a rename or removal of the webhook.
- A webhook cannot alert everyone.

## Managing

All routes need VIEW_CHANNEL and MANAGE_WEBHOOKS (`missing_permission`, `details.permission`);
create and rotate also SEND_MESSAGES. Only text channels (`channel_not_found`).

| Route | Body and answer |
|-------|-----------------|
| `GET /api/channels/:id/webhooks` | `{webhooks: [{id, channelId, name, avatar, createdAt, active}]}`, oldest first |
| `POST /api/channels/:id/webhooks` | `{name, avatar?}` -> 201 `{webhook, token}` |
| `PATCH /api/channels/:id/webhooks/:webhookId` | `{name?, avatar?}` -> webhook; `avatar: null` clears |
| `POST /api/channels/:id/webhooks/:webhookId/rotate` | `{webhook, token}`; the old token stops working |
| `DELETE /api/channels/:id/webhooks/:webhookId` | `{success}` |

- Name: one visible line, up to 80 (`invalid_body`). Avatar: file name of your own upload
  (`avatar_url_invalid`).
- 15 per channel (`webhook_limit_reached`, `details.max`). Another channel's webhook is
  `not_found`.
- Create, change, rotate and delete share a limit per account: 60 at once, then 1 per second.

## Posting

| URL | Body | Success |
|-----|------|---------|
| `POST /api/webhooks/:id/:token` | Discord | 204; with `?wait=true`, 200 and a Discord-style message |
| `POST /api/webhooks/:id/:token/slack` | Slack | 200 `ok` |

`Content-Type` must be `application/json`; the Slack URL also takes
`application/x-www-form-urlencoded` with a `payload` field. No sign-in is read.

| Refusal | When |
|---------|------|
| `not_found` 404 | unknown id or wrong token |
| `forbidden` 403 | the issuer may no longer post |
| `invalid_body` 415 / 413 / 400 | wrong content type / over 128 KiB / not the shape below |
| `message_empty` | nothing to show |
| `content_too_long` | text over 4000 |
| `rate_limited` 429, `Retry-After` | per webhook 10 at once then 1 per 2 s; per address 120 per minute on both URLs together |

### Native and Discord body

Unknown fields are ignored; null and empty count as absent.

| Field | Rule |
|-------|------|
| `content` | text, up to 4000 |
| `username` | name for this message, up to 80; blank means the webhook's |
| `avatar_url` | http or https without credentials, up to 2048 |
| `embeds` | up to 10 cards |
| `allowed_mentions` | `{parse: [users, roles, everyone], users: [..100], roles: [..100]}` |

A card: `title` (256), `description` (4096), `url`, `color` (integer 0 to 0xFFFFFF),
`author.name` (256), `footer.text` (2048), `image.url`, `thumbnail.url`, `fields` (25 of
`{name (256), value (1024), inline?}`, name and value required). The text of all cards together is
at most 6000. A card with nothing to show (only a url or colour) is `invalid_body`.

No files, components, or editing and deleting through the URL. The server never fetches a card's
image addresses; the reader's browser loads them, without a referrer. Links in `content` get
ordinary link previews ([embeds.md](embeds.md)).

```sh
curl -H 'Content-Type: application/json' \
  -d '{"content":"Build passed","embeds":[{"title":"main","color":5763719}]}' \
  https://chat.example.com/api/webhooks/ID/TOKEN
```

### Slack body

- `text`, or `blocks` which win over it (the text of blocks, fields and elements, one per line).
- `username`, `icon_url`.
- `attachments` become cards: `title`, `title_link`, `pretext` and `text` (description), `fields`
  `{title, value, short}`, `color` (`good`, `warning`, `danger` or 6 hex digits), `author_name`,
  `footer`, `image_url`, `thumb_url`. `fallback` is used only if nothing else shows.
- Slack markup is converted: `*bold*`, `~strike~`, `<url|label>` links, `&lt;` `&gt;` `&amp;`.
  `<!here>`, `<!channel>`, `<!everyone>` become plain text. Code is left alone.

## Mentions

- `<@userId>` alerts that member.
- A role alerts only if anyone may mention it in the space.
- `@everyone` and `@here` are text and never alert.
- `allowed_mentions` narrows this; a mention it excludes is broken apart so it does nothing.

## What readers and clients get

The message has `userId: "webhook:<webhookId>"`, a `user` built from the stored name and avatar,
`webhookId` and `webhookName`. Cards are embeds of type `webhook`. It notifies like any message
([push.md](push.md)). The search filter `from:` matches accounts only.

Client rules that are easy to break:

- A webhook author is not a user: it must not enter user caches, profiles or member lists.
- Messages group only while name and avatar are equal.
- A message with cards and no text still needs a preview, built from the cards (`card_text` in
  `crates/ui/src/talk/previews.rs`; the server does the same for bookmarks).

The server's own logs record route patterns, never the sent path, so the token is not logged. A
reverse proxy that writes access logs would record it.

## Where it is

| Path | What |
|------|------|
| `crates/services/src/webhooks/mod.rs` | management, tokens, issuer check |
| `crates/services/src/webhooks/{deliver,payload}.rs` | delivery, limits, the message and its cards |
| `crates/services/src/webhooks/{discord,slack}.rs` | the two body formats |
| `crates/server/src/http/webhooks.rs` | routes |
