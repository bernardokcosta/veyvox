# Incoming webhooks

A webhook is a private URL that posts messages in one text channel. Whoever has
the URL can post there and do nothing else: read nothing, edit nothing, reach no
other channel. The URL takes the JSON of Discord's webhooks and, under `/slack`,
that of Slack's, so a tool that already supports either works unchanged.

Use a webhook when something only needs to announce (CI, monitoring, a form).
Use a [bot](bots.md) when it has to read, answer, react or join voice: a bot is
an account and a member of the space, a webhook is neither.

Source files:
- `packages/server/src/routes/webhooks.ts` -- management and execute routes
- `packages/server/src/utils/webhooks.ts` -- token, issuer check, avatar files
- `packages/server/src/utils/webhookPayload.ts` -- the two payloads (pure)
- `packages/server/src/utils/messageAuthors.ts` -- the author a message shows
- `packages/shared/src/webhookCards.ts` -- the preview text of a card
- `packages/web/src/components/modals/ChannelWebhooks.tsx` -- Channel settings > Webhooks
- `packages/web/src/components/chat/embeds/WebhookEmbed.tsx`, `ui/WebhookBadge.tsx`

---

## Model

- **No account.** A webhook has no `users` row, not even a shared placeholder, so
  it cannot appear in a member list, user search, DM, count or the admin panel.
  `messages.user_id` is null for its messages and a `webhook_messages` row holds
  what they showed when sent: name, avatar, the webhook's own name, the role
  mentions that alert, the cards. Renaming or deleting a webhook leaves history
  as it was.
- **On the wire** the message is a normal `MessageWithUser` whose `userId` is
  `webhook:<id>` (`webhookAuthorId`) and whose `user` is built from that row,
  plus `webhookId` and `webhookName`. No user route accepts the id. The client
  keeps these authors out of the `userViews` cache, because each message may have
  its own name and avatar.
- **Token.** `bsw_` and 32 random bytes in base64url. The server stores its
  SHA-256, compares in constant time and shows it once, on creation and on reset
  (`Cache-Control: no-store`). It cannot be read back; resetting replaces it and
  the old URL stops at once. It does not depend on `JWT_SECRET`.
- **Issuer.** `webhooks.issuer_id` is who created or last reset the URL. Every
  delivery needs that person to still hold VIEW_CHANNEL, MANAGE_WEBHOOKS and
  SEND_MESSAGES in the channel; otherwise it answers `403 forbidden` and the
  webhook lists as `active: false`. A manager who resets the URL takes it over.
  A member who leaves therefore does not keep a way in.
- **Limit.** `MAX_WEBHOOKS_PER_CHANNEL` (15), `409 webhook_limit_reached`.
- **Avatar.** The configured one is an upload of the manager who sets it, claimed
  as a bot's avatar is (`resolveAvatarUpload`). The file stays while the webhook
  or any message still shows it.
- Deleting the channel or the space deletes its webhooks, their messages and the
  avatar files nothing else uses.

## Management

JWT required; text channels only (`404 channel_not_found`). Permissions are read
at channel scope and the refusal names the missing one, VIEW_CHANNEL first.

| Route | Needs besides VIEW_CHANNEL and MANAGE_WEBHOOKS |
|---|---|
| `GET /api/channels/:channelId/webhooks` → `{ webhooks }` | |
| `POST /api/channels/:channelId/webhooks` `{ name, avatar? }` → 201 `{ webhook, token }` | SEND_MESSAGES |
| `PATCH /api/channels/:channelId/webhooks/:id` `{ name?, avatar? }` → webhook | |
| `POST /api/channels/:channelId/webhooks/:id/rotate` → `{ webhook, token }` | SEND_MESSAGES |
| `DELETE /api/channels/:channelId/webhooks/:id` → `{ success }` | |

A webhook of another channel is `404 not_found`. A name is one visible line of up
to 80 characters. Changes are 30 per minute per account, for each route.

## Posting

```
POST /api/webhooks/:id/:token          Discord body → 204, or the message with ?wait=true
POST /api/webhooks/:id/:token/slack    Slack body   → 200 "ok"
```

The token is the whole authority: the routes read no session, so a page that
makes a browser post here gains nothing from who is signed in.

| Answer | When |
|---|---|
| `404 not_found` | unknown id or wrong token, not told apart |
| `403 forbidden` | the issuer could no longer post there |
| `400 invalid_body`, `content_too_long`, `message_empty` | the payload |
| `413`, `415` | over 128 KiB; not JSON (or, for `/slack`, a form) |
| `429 rate_limited` | see below |

**Rate limits.** Per webhook, from any address: a burst of 10 messages, then one
every two seconds, counted only once the token is right. Per address, on each of
the two routes: 120 requests per minute, right or wrong. The general limits of
[api.md](api.md) apply before both.

### Payloads

`parseWebhookPayload` copies known fields one by one and ignores the rest. Empty
and null fields count as absent, since integrations send both.

- `content` up to the length of any message, `username`, `avatar_url`, `embeds`
  (up to 10, 6000 characters together), `allowed_mentions`.
- Embeds: `title`, `description`, `url`, `color`, `author.name`, `footer.text`,
  `image.url`, `thumbnail.url`, `fields` (up to 25), with Discord's lengths. They
  are stored as embeds of type `webhook` ([embeds.md](embeds.md)).
- Not supported: files (`multipart/form-data`), `components`, threads, `tts`,
  editing or deleting a message through the URL.
- **URLs** must be http or https without credentials. The server never requests
  them: the reader's browser loads the images, without a referrer, as it does any
  image link in a message.

`parseSlackPayload` turns a Slack body into that shape and through the same
checks: `text` or, when present, `blocks` (their text), `attachments` as cards,
`username`, `icon_url`; `*bold*`, `~strike~`, `<url|label>` outside code. Older
tools may send a form with a `payload` field; only this route accepts forms.

### Mentions

A webhook has no permissions, and its issuer's MENTION_EVERYONE is not lent to
whoever holds the URL:

- `@everyone`, `@here`, and Slack's `<!here>` and `<!channel>` stay as text and
  never alert. `mentionEveryone` is always false.
- A role alerts only when the space marked it mentionable
  (`freelyMentionableIds`), and `allowed_mentions` does not exclude it. The ids
  are stored on delivery, not read from the text later.
- `<@userId>` alerts that member. With `allowed_mentions` that excludes them, the
  token is broken with a zero-width space.

## In the client

- The author shows a WEBHOOK badge instead of BOT; hovering it tells the
  webhook's own name when the message was sent under another. There is no profile
  card and no author menu.
- Messages group only while name and avatar are the same.
- Nobody can edit the message. MANAGE_MESSAGES deletes it. Replies, reactions,
  pins, bookmarks, search and unread counts work as for any message; `from:`
  finds only accounts.
- A message with cards and no text previews as `webhookCardText` in replies,
  pins, bookmarks and notifications.
- Channel settings opens for whoever holds MANAGE_WEBHOOKS in the channel, from
  the gear on desktop and the channel's menu on phones.

## Keeping the URL secret

The token is in the path. The server's own logs and diagnostics store the route
with ids and tokens replaced ([diagnostics.md](diagnostics.md)). A reverse proxy
with access logs records full paths unless told not to: leave out or redact
`/api/webhooks/` there. The bundled Caddy configuration writes no access log.

Covered by `routes/webhooks.test.ts`, `utils/webhookPayload.test.ts`,
`db/migration.webhooks.test.ts`, `modals/ChannelWebhooks.test.tsx` and
`chat/Message.webhook.test.tsx`.
