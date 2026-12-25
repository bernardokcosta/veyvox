# Load tests

Tools to find the limit of one installation, by hand, on the machine in
question. Nothing here runs in CI or ships in the Docker image, and no result is
valid for another machine.

| File | What it does |
|---|---|
| `seed.mjs` | Creates a new disposable instance directory: accounts, one space, channels, message history. |
| `ws.k6.js` | k6 scenarios against a server started on that directory. |
| `game-call.mjs` | A whole call with a game open, in real browsers: what Veyvox costs the game. |
| `sqlite-bench.mjs` | Writes, history reads, WAL size and snapshot time of SQLite alone. Needs no server. |

Both `.mjs` tools only write to a directory that does not exist yet. Never point
the k6 script at an instance people use: it posts thousands of messages.

[k6](https://grafana.com/docs/k6/latest/set-up/install-k6/) is AGPL-licensed and
stays an external program: install it separately, do not add it as a dependency.

## SQLite alone

```bash
node scripts/load/sqlite-bench.mjs --messages 200000 --out /path/on/the/real/disk/bench
```

Prints JSON. `--out` decides which disk is measured (delete the directory
afterwards); without it the temporary directory is used and removed. Compare
`insertOneCommit` with `insertDuringSnapshot` to see what a scheduled backup
costs, and repeat with a larger `--messages` to see how `historyPage` grows.

## The whole server

1. `node scripts/load/seed.mjs --users 500 --messages 200000` prints the two
   commands below with their paths filled in. The directory holds login tokens
   that work on that database only.
2. Start the server with the generated `server.env`. It listens on
   `127.0.0.1:3999` with rate limits off (all simulated clients share one
   address) and metrics on `127.0.0.1:9464`.
3. Run each scenario and raise `CLIENTS` until latency or failures climb:

   ```bash
   k6 run -e SEED=<dir>/seed.json -e SCENARIO=steady    -e CLIENTS=100 scripts/load/ws.k6.js
   k6 run -e SEED=<dir>/seed.json -e SCENARIO=ramp      -e CLIENTS=500 scripts/load/ws.k6.js
   k6 run -e SEED=<dir>/seed.json -e SCENARIO=reconnect -e CLIENTS=500 scripts/load/ws.k6.js
   ```

   | Scenario | Clients do |
   |---|---|
   | `steady` | Stay connected for `DURATION` seconds (60), send a message about every `SEND_EVERY` seconds (5), read history every `HISTORY_EVERY` seconds (15). |
   | `ramp` | The same in 30-second sessions, growing to `CLIENTS` over `DURATION`. |
   | `reconnect` | All connect in the same second, `ROUNDS` times (5), as after a restart. |

4. During each run read CPU, memory, event-loop delay, database and WAL size:

   ```bash
   curl -s http://127.0.0.1:9464/metrics | grep -v _bucket
   ```

   CPU use is the difference of two `process_cpu_seconds_total` readings divided
   by the seconds between them. Event-loop delay covers the time since the
   previous reading.

Running k6 on the same machine takes CPU from the server. For numbers worth
publishing, start the server with `HOST=0.0.0.0` on a private network and run k6
from another machine with `-e ORIGIN=http://<server>:3999 -e ALLOW_REMOTE=1`.

Voice, video and screen sharing go through LiveKit and are measured separately,
with LiveKit's own `lk load-test`.

## A game in a call

`game-call.mjs` measures what Veyvox costs a running game: it starts a server, a
LiveKit and up to six people in real browsers, who speak, show a camera and share
a screen, and opens a small probe game (`game-probe/`) for all of them. Build
first (`pnpm build`), and leave the computer alone while it runs.

```bash
node scripts/load/game-call.mjs --livekit <livekit-server> --browser <msedge or chrome> --frame-work 0 --label before --out <dir>
```

- `--browser` may be the Electron binary (then `--peer-browser` names the browser
  of the others). `--mobile` measures the phone layout, `--slow 4` a slower
  processor, `--frame-work 8` a game that works 8 ms per frame.
- The JSON holds the round trip of the game's packets, Veyvox's part of their way
  (`hostToGame`, `gameToPublish`), the game's frame times, long tasks with their
  causes, renders per minute, and processor use per process.
- `--script <module>` runs a module's default export in the measured call instead
  of waiting, to click, press keys or limit the network.
- Without a window Edge sometimes declares the page hidden by itself, and the game
  then draws nothing. Repeat a run whose `game.frameGaps` has far fewer frames.
- All people run on this one computer, so compare two builds on it; the numbers say
  nothing about another. Repeat each run and interleave the builds.

The counters come from `utils/gamePerf.ts` in the web client, off unless
`localStorage['veyvox-game-perf']` is `'1'`. In any call, set it, reload, play and
read `veyvoxGamePerf.report()` in the console. Nothing is sent anywhere.

## Report template

```markdown
### <date>, Veyvox <version / commit>

- Machine: <CPU, cores, RAM, disk type, OS, Node, Docker or not>
- k6: <version>, on <the same / another> machine
- Dataset: <users> users, <channels> channels, <messages> messages
- SQLite: <pragmas from sqlite-bench>

| Scenario | Clients | Ready p95 | Delivery p95 | History p95 | Failures | CPU (cores) | RSS peak | Loop delay p99 |
|---|---|---|---|---|---|---|---|---|
| steady | | | | | | | | |
| ramp | | | | | | | | |
| reconnect | | | n/a | n/a | | | | |

| SQLite | p50 | p95 | p99 | max |
|---|---|---|---|---|
| Insert, one commit | | | | |
| Insert during a snapshot | | | | |
| History page | | | | |

- Database: <bytes>, WAL peak: <bytes>, snapshot: <in process> / <child process>
- First limit reached: <what gave way first, at how many clients>
```
