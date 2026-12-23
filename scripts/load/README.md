# Load tests

Tools to find the limit of one installation, by hand, on the machine in
question. Nothing here runs in CI or ships in the Docker image, and no result is
valid for another machine.

| File | What it does |
|---|---|
| `seed.mjs` | Creates a new disposable instance directory: accounts, one space, channels, message history. |
| `ws.k6.js` | k6 scenarios against a server started on that directory. |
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
