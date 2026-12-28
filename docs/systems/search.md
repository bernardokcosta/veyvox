# Search

Finding messages in one channel or conversation, and loading the history around a result. There is
no search across conversations.

## Rules

- A search needs the right to read what it searches: VIEW_CHANNEL and READ_MESSAGE_HISTORY in a
  channel (`channel_not_found`, `missing_permission`), membership of a conversation
  (`dm_not_found`, `not_dm_member`).
- Results are newest first. `totalCount` counts every match, not just the page.
- 60 searches at once, then 2 per second per account (`rate_limited`).

## Searching

`GET /api/channels/:id/search` and `GET /api/dm/:id/search` answer `{results: Message[],
totalCount}`. All filters are optional and combine; with none, every message matches.

| Parameter | Meaning |
|-----------|---------|
| `q` | part of the text, trimmed. Case is ignored for ASCII letters only. `%`, `_` and `\` are literal |
| `from` | exact username, case ignored; an unknown name finds nothing |
| `has` | `file`, `image` or `link` (the text contains `http://` or `https://`); other values are ignored |
| `before`, `after` | ISO 8601 day (its start, UTC) or time, strictly older or newer; invalid is ignored |
| `offset` | default 0 |
| `limit` | 1-50, default 25 |

- A channel search finds messages of members and webhooks, not system messages.
- A conversation search finds everything except pin notices.
- `q` and `has=link` never match stickers.
- Text inside webhook cards is not searched.

## Loading around a message

`GET /api/channels/:id/messages/around?messageId=&limit=` (and `/api/dm/:id/...`) returns a plain
list, oldest first: up to `limit/2` older messages, the message, up to `limit/2` newer. `limit` is
50 by default, 100 at most. Permissions are those of search. It is not filtered. Refusals:
`validation_failed` (no or bad `messageId`), `message_not_found` (not in this conversation).

To continue from there, use history paging: `GET .../messages?before=` or `?after=` with a message
id (50 by default, 100 at most; both is `paging_cursor_conflict`). 
Client rule: fewer than `limit/2` messages newer than the target means the window reaches the
present. Otherwise the client holds a detached window and must not treat it as the latest messages
([message-list.md](message-list.md)).

## Why there is no index

Search reads the conversation's messages. Measured on 300,000 messages (SQLite default cache):
reading a conversation of 110,000 took about 90-140 ms and one of 800 about 3-13 ms. A trigram
index made rare words instant, but it covers all conversations, so a common word took longer in the
small one (30-138 ms), it cannot do one or two letters, and it made the database two to three times
larger. It would only help conversations of over 100,000 messages.

## Bookmarks

A bookmark is the caller's private copy of a message, so it outlives the original.

| Route | Answer |
|-------|--------|
| `GET /api/bookmarks?cursor=&limit=` | `{items, nextCursor}`, newest saved first; `limit` 1-100, default 30 |
| `GET /api/bookmarks/keys?kind=channel\|dm&channelId=` | ids of the messages bookmarked there |
| `PUT /api/bookmarks/:kind/:messageId` | 201 new, 200 already saved |
| `DELETE /api/bookmarks/:kind/:messageId` | `{success}`, also if not saved |

`cursor` is the opaque `nextCursor` of the previous page. A message that is missing or unreadable
is `message_not_found` alike; a system message is `validation_failed`. `status` is `ok`, `edited`,
`deleted` or `unavailable`. Attachments keep their names; their `state` says whether the file is
still there. The owner's sessions get `bookmark_added` and `bookmark_removed`.

## Where it is

| Path | What |
|------|------|
| `crates/services/src/messages/search.rs` | search |
| `crates/services/src/messages/history.rs` | paging and loading around |
| `crates/services/src/bookmarks/` | bookmarks |
| `crates/server/src/http/{search,messages,bookmarks}.rs` | routes |
