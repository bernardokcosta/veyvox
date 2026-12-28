# Bot examples

Zero-dependency Node clients for the Bot API (Node 22 or newer). The reference is `docs/systems/bots.md`.

1. Turn on Settings > Developer > Developer Mode, then in Settings > Bots create a bot and copy the token (it is shown once).
2. Bring the bot into a space (Settings > Bots, or `POST /api/bots/:id/spaces`) or message it directly.
3. Run an example:

```sh
VEYVOX_URL=https://chat.example.com BOT_TOKEN=... node examples/bots/echo.mjs
```

| File | Behaviour |
|------|-----------|
| `client.mjs` | REST helper and a reconnecting WebSocket loop |
| `echo.mjs` | Repeats direct messages |
| `mention-reply.mjs` | Answers when mentioned (channels, group DMs) and to everything in a 1-on-1 DM |
| `react.mjs` | Reacts to messages containing `!ok` |
| `slash.mjs` | Registers slash commands (`/play`, `/stop`, `/poke` with typed options, `/music` with subcommands, `/purge` for moderators only) and answers them |
| `voice.mjs` | A radio that plays `.opus` files in several voice channels at once (`/radio`, `/leave`; `STATIONS` is the folder of the files) |
| `ogg.mjs` | Reads the Opus packets out of such a file, for `bot_voice_sound` |

What a bot does with an event is the bot's own code. The server sends every event the bot may see, and it does not decide for the bot when it speaks.
