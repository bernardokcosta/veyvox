# Message list

How a conversation is loaded, what stands in it, and how it stays where the reader is while messages
come and go. The same code serves the apps and the browser.

## Where it is

| Path | What |
|---|---|
| `crates/client/src/world/history.rs` | the messages that are kept, and what has to be asked for |
| `crates/client/src/world/unread.rs`, `talk.rs` | up to where a conversation was read |
| `crates/ui/src/talk/list.rs` | the list: where it goes, when it asks for more, when something counts as read |
| `crates/ui/src/talk/lines.rs` | what stands below what: days, heads, the line above what is new |
| `crates/ui/src/talk/positions.rs` | where somebody stopped reading |
| `crates/ui/src/talk/row.rs`, `files.rs`, `previews.rs` | a message and what is in it |
| `vendor/blitz-dom/src/scroll_anchor.rs` | what holds the list still in the apps |
| `crates/web/src/anchor.rs`, `browser/lists.rs` | the same in a browser |

## What is kept

A `History` is a part of a conversation **without gaps**. That is the rule behind everything here.

- The server is asked for 50 messages at once (`PAGE`): the newest, those before or after one, or those
  around one (`Window`).
- The answer to `Newest` or `Around` takes the place of what was there. `Before` and `After` are only
  added if the list still begins or ends at the message they were asked for. Otherwise they would leave a gap.
- `is_present` says whether the last one is the newest there is. If it is not, a message that arrives is held
  back and not shown after a gap. As soon as the list reaches the newest message, what was held is added.
- What changed while an answer was on its way (edited, deleted, reactions) is done once more to the
  answer: that can be older.
- At most 200 messages of a conversation stay when new ones arrive. The oldest go, and can be loaded again.
- The 20 conversations that were looked at last are kept.

After a break that the session survived, the server sends what was missed
([websocket.md](websocket.md)). With a new session nobody knows what is missing. Only the conversation that
is open is kept then, to show it until its newest messages are there; all others are asked for when
somebody opens them.

## What stands in the list

`lines()` is a pure function from messages to lines.

- **A head** (picture, name, time) is above the first message of somebody. The next ones go without if less
  than 5 minutes lie between them, it is the same day, and nothing stands between them. A webhook that writes
  under another name gets another head.
- **A day** has a line with its date above its first message.
- **New** has a line above the first message that somebody else wrote after what was read. If it is also the
  first of a day, both are one line. It stays where it is until the conversation is closed.
- **What was sent and is not with the server yet** stands at the end.
- **What a bot said only to the reader** ([bots.md](bots.md)) stands where its time belongs. If newer
  messages are missing, what is newer than the last one is not shown yet.

## Holding still

The list says what it wants with three attributes, and the engine that draws does it:

| Attribute | What |
|---|---|
| `data-scroll-anchor="end"` | follow the end while the reader is within 150 pixels of it. Otherwise hold the first row that is seen |
| `data-scroll-anchor="row"` | always hold a row: the end of the list is not the newest message |
| `data-scroll-row` | this is a row |
| `data-scroll-here="<number> <pixels>"` | go to this row once for every new number, and leave so much free above it. `center` puts it into the middle |

In the apps the place is corrected between layout and drawing, so nothing is ever seen at the wrong one. A
browser has `overflow-anchor` for a part of this, but it does not follow the end and not every browser has
it. So `browser/lists.rs` turns it off and corrects the place itself, when the content or a size changed and
before that is drawn. Both follow the same rules, and each has tests for them.

So nothing else has to know about scrolling: not a picture that gets its size, not the keyboard of a phone,
not a field that grows. Nobody else may set the offset of the list.

**The end is not covered.** The field to write in floats over the list. It measures itself and says in
`--composer-clearance` how much room it takes with 12 pixels above it. The list has that as its padding at
the end, so growing the field moves the messages like any other change. The line that says who is writing adds its height
while it is there: the messages go up for it and down again after it.

## Where a conversation opens

1. At a message that somebody came for: a result of a search, a bookmark, a notice, an answer.
2. Where the reader stopped, if they left it above the end since the app was started.
3. At the first message that is new, with 64 pixels above it. If what was read last is not among the newest
   messages, the part around it is loaded.
4. At the end.

The place is remembered 100 ms after the list stopped moving, as the first message that is seen and how far
its top is from the top of the list. It is not kept over a new start: then what is new matters more.

## Loading more

- Less than 250 pixels from the top the list asks for older messages, and as close to the end for newer ones
  if there are any.
- Above the first message is a room of 200 pixels as long as there are older ones. Grey rows appear in it
  after 50 ms. Its height never changes, so nothing moves when loading begins or ends. The welcome takes
  its place at the beginning of a conversation.
- The first messages of a conversation show grey rows after 200 ms. If they cannot be loaded, the list says
  so and offers to try again. If only more of them cannot be loaded, the next scroll asks again.
- Grey rows and errors lie over the list and never take its place: it would lose where it is.

## Going to a message

A message that is loaded goes to the middle and shines for two seconds. One that is not is loaded with those around it.
If it is gone or cannot be loaded, a short message says so and the list stays where it is.

The button to the newest message appears when the end is more than 5000 pixels away, or when newer messages
are not loaded. It loads them if it has to. Sending a message does the same: it belongs at the end.

## What counts as read

A conversation is read when its newest message is loaded and the reader was within 150 pixels of the end for 200 ms.
While newer messages are missing nothing is marked. To mark something as unread again puts the
border before that message, and it stays so until the next message is seen.

## What is drawn again

A message is behind a pointer (`Shared`), and two are the same only if the pointer is. So a change
anywhere compares one pointer for every row, and only the row whose message changed is drawn again.
What a row takes from elsewhere, such as the name and colour of its author, is a small part of its own
(`use_part`) that is compared before anything is drawn.

## What is done with a message

Above a message, where the mouse is, there is only what is done most: three emojis, all others, reply, change an own one, and
more. More opens the same menu as the right button or a long press, and everything else is only there. Deleting has to be chosen
twice. The icons of both are outlines of one family (`talk/menu.rs`).

## Room for pictures

Whatever is in a message should have its size before it is loaded: the list holds still anyway, but what is
below it moves.

| What | Its room |
|---|---|
| Pictures and films that were sent, pictures behind links | from their width and height, at most 400 × 300 |
| Films of other sites | 16:9 |
| Players of songs | the height that the preview says, or 152 pixels for Spotify and 200 for others |
| Small pictures of a page | 80 × 80 |
| Moving pictures of Tenor, Klipy and Giphy, and pictures of which no size is known | none: they take it when they are there |

See [embeds.md](embeds.md) for where the sizes come from.
