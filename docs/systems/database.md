# Database

One SQLite file per instance, `veyvox.db`. The tables and their columns are in
`crates/store/src/schema/`, which is short and commented: read it there. This document
has what the file does not say.

## Rules

- **`Store` is the only way in.** Everything that changes goes through one writer thread, everything
  else through a pool of readers. Queries live in the service that needs them.
- **A released migration never changes.** It is only followed by another one.
- **Never delete `data/`** to start again: it holds the database, the uploads and the backups.
- SQLite is the truth. What the server keeps in memory ([server.md](server.md#facts)) is read from it at
  the start.
- What it can carry is measured with `node benchmarks/bench.mjs database`, see
  [benchmarks](../../benchmarks/README.md#database).

## Conventions

- **Ids** are integers of 64 bits: 42 of milliseconds since 2024, then worker and sequence. They sort by
  age, and the primary key is the position of the row in the file. On the wire they are strings, because
  a JavaScript number cannot hold them. Stickers, packs and game icons have the hash of their content or
  a UUID instead.
- **Times** are milliseconds since 1970, **flags** are 0 or 1, **permissions** are the 64 bits of
  [permissions.md](permissions.md).
- Tables are `STRICT`: a text cannot end up in a number.
- Foreign keys are on. Deleting a space deletes what is in it. Where a column has no foreign key, the row
  is meant to outlive what it names, or code deletes it; the reason is in the table below.

## What is special

| Table | What to know |
|---|---|
| `conversations` | A channel and a direct conversation each have a row here with the same id. So messages, reactions, pins and read states exist once for both. Triggers delete it with the channel or conversation |
| `users` | The row of a deleted account stays, emptied, so that its messages keep an author. Nothing cascades then: `accounts/deletion.rs` deletes what has to go |
| `roles` | The role with the id of the space is `@everyone` |
| `channel_overrides`, `category_overrides` | `target_id` is a role or a member, so it has no foreign key |
| `dm_channels` | `pair_key` names the two people of a one-to-one conversation, so there can be only one |
| `messages` | Without `user_id` it was written by a webhook, whose name is in `webhook_messages`. That outlives the webhook |
| `message_send_keys` | The `clientId` of a message, for 7 days, so that a repeated request sends nothing twice. It outlives the message, or a repeat would send a deleted one again |
| `dm_pin_notices` | Which system messages announce a pin, so that counting unread messages can leave them out without reading them |
| `read_states` | No row means nothing was read |
| `message_bookmarks`, `bookmark_attachments` | Copies. They stay when the message or the space goes |
| `open_calls` | Calls that are going on. What is there at a start was interrupted, and its message is finished then |
| `sticker_assets`, `game_icon_assets` | One picture for everybody who uses it. It cannot go while something refers to it; the daily cleaning takes what nobody does |
| `game_round_results`, `game_player_stats` | A result stays when its channel goes, or players would lose their level. Deleting the space deletes them |
| `instance_settings` | One row. An empty setting means that the environment decides. `terms_revision` only grows |
| `accepted_terms` | The last terms that an account accepted. No row means none, as for accounts from before there were any |

**Indexes.** `messages_by_conversation` carries the author and the type, so that unread messages are
counted from the index alone. `messages_with_mentions` has only messages with an `@`; a query uses it only
if it repeats the condition `instr(content, '@') > 0`. Search reads messages without an index of words
([search.md](search.md)).

## Writing

```rust
store.write(move |write| {
    write.execute("…", (…))?;
    write.after_commit(move || …);
    Ok(result)
}).await?
```

- The closure runs on the writer thread, one after another. What waits at that moment, up to 128 changes,
  shares one transaction, because the disk is what takes long. Each has a savepoint: one that fails or
  panics undoes itself and nobody else.
- `after_commit` runs once everything is stored, in the order of the changes. It has to be quick: it holds
  up every other write. It is where memory changes and people are told.
- The answer comes after that. If the caller stops waiting, the change happens all the same.
- Look at what you rely on inside the closure. Between a check outside and the closure, others write.
- Never hash, resize or wait for the network in it.

`store.read(…)` runs on one of 4 readers. It sees everything that was written before it started.
Several queries see the same state only inside a transaction.

The file is in WAL mode with `synchronous = NORMAL`: a power cut can lose the last moments, but not damage
the file. Copy it with `veyvox backup`, not with `cp`, which misses the `-wal` file.

## Changing the schema

1. Add `crates/store/src/schema/000N_name.sql` and a line for it to `STEPS` in `migrations.rs`, with the
   next `NEWEST`.
2. Test it on a file of the step before, in `crates/store/tests/store.rs`.
3. If it is about a table named above, change this document.

At the start the server applies the steps a file does not have, each in a transaction. The number of the
last one is SQLite's `user_version`. Before it changes a file it copies it into the backups with the
reason `pre-migration` ([admin.md](admin.md)). A file from a newer Veyvox is refused rather than
damaged: to go back, use the copy.

## From Veyvox 1.x

The first start converts the old database, `backspace.db`, into a new `veyvox.db` beside it. `DB_PATH`
may still name the old file. `veyvox convert <old> <new>` does the same by hand.

- The old file is only read. The new one is built as `veyvox.db.converting` and gets its name when it is
  complete, so an interrupted conversion starts over.
- It has to come from 1.18.7. An older one is refused: run that version once, then update.
- Accounts, sign-ins, bot tokens, webhooks and push subscriptions go on working; ids stay the same
  numbers.
- A row that cannot exist without something that is gone is left out. The log says how many, by table.
- An instance that still has the name `Backspace` becomes `Veyvox`. Any other name stays.
- At the end every reference is checked. If one leads nowhere, there is no new file.

**Going back** means the old version with the old file. What was written since is lost.

## Where it is

| Path in `crates/store` | What |
|---|---|
| `src/schema/` | the migrations |
| `src/store.rs`, `writer.rs`, `readers.rs` | opening, writing, reading |
| `src/convert.rs` | databases of 1.x |
| `src/backups.rs` | copies of a running database |
| `tests/convert.rs`, `tests/store.rs` | converting an old file, and what a write promises |
