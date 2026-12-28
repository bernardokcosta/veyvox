# Benchmarks

What Veyvox can carry on a certain computer: chat, the database, voice and video, what people hear
when a media worker fails, and what sharing the screen costs a game. Nothing here is in a release,
and no number holds for another computer.

Everything runs on this computer, on data made up for it. The tool starts a server of its own at
`127.0.0.1`, on a copy of that data in the temporary directory, and removes the copy afterwards. It
refuses a directory that it did not make, and there is no way to name another server.

## Before the first run

| For | What |
|---|---|
| everything | `cargo build --release --locked -p veyvox --bin veyvox --example benchmark` |
| `chat` | [k6](https://grafana.com/docs/k6/latest/set-up/install-k6/) 2 on the `PATH`, or its path in `K6`. It is AGPL-licensed and stays a program of its own, never a dependency |
| `calls`, `recovery` | `pnpm build`, `cargo build --release --locked -p veyvox-media`, and Chrome or Edge (`CHROME` names another one) |
| `game` | Windows, a game, [PresentMon](https://github.com/GameTechDev/PresentMon) and a second device that watches |

`veyvox-media` runs on Linux only. On Windows, build it inside WSL and say how to reach it, see
[Windows](#windows).

## Commands

```bash
node benchmarks/bench.mjs prepare  --data /tmp/veyvox-50k --people 1000 --messages 50000
node benchmarks/bench.mjs database --data /tmp/veyvox-50k
node benchmarks/bench.mjs chat     --data /tmp/veyvox-50k --scenario steady --clients 100,500
node benchmarks/bench.mjs calls    --data /tmp/veyvox-50k --people 2,5,10 --sends voice,camera
node benchmarks/bench.mjs recovery --data /tmp/veyvox-50k --people 2 --rooms 4 --workers 2
node benchmarks/bench.mjs compare  before/result.json after/result.json
node benchmarks/bench.mjs clean    --data /tmp/veyvox-50k
```

Each run writes `result.json`, with every round, and `summary.md` to `benchmarks/results/`, which git
ignores, or to a new directory named with `--out`. Both say the commit, the computer and the settings.
Neither has sessions or the names of anybody or of the computer. The directory of the data does hold
sessions. They are good for that data only.

| Option | Usual | What |
|---|---|---|
| `--people`, `--channels`, `--messages`, `--seed` | 100, 20, 50000, 1 | for `prepare`: the same seed makes the same texts, by the same people, in the same channels |
| `--warmup` | 60 | seconds that are not measured; 5 for `database`, 10 for `recovery` |
| `--seconds` | 300 | seconds that are measured; 30 for each part of `database` |
| `--rounds` | 3 | how often each case is measured; 1 for `recovery` |

Options of cases take several values, such as `--loss 0,1,3,5`. Every combination is a case. With the
usual times a case takes 18 minutes. `--warmup 5 --seconds 20 --rounds 1` shows in a minute whether
everything works, and little more.

Close other programs, and run one benchmark at a time. When the computer was more than 85 % busy the
report says so: then the load, not Veyvox, may have been what was measured.

## Chat

| `--scenario` | What people do | Look at |
|---|---|---|
| `idle` | they are connected | `serverKiBPerConnection`, `readyMs`, `disconnected` |
| `steady` | each sends a message every `--every` seconds (5) and reads a page every `--history` (15), all in one space | `acknowledgedMs`, `deliveredMs`, `historyMs` |
| `channel` | the same, everybody in one channel | `receivedPerSecond`, `deliveredMs` |
| `groups` | the same, in spaces of ten people | the same |
| `ramp` | `steady` with a fifth of `--clients`, two fifths and so on, until it is no longer stable | `lastStableClients` |
| `reconnect` | everybody loses the connection in the same moment, `--waves` times (5) | `backMs`, `syncedMs` |
| `lost-answer` | everybody sends each message twice, as if no answer had come | `doubled`, `missing` |

- `acknowledgedMs` is until whoever sent a message has the answer, `deliveredMs` until somebody else
  has the message. The second is counted for each person who gets it.
- `syncedMs` is until somebody is connected again, has read the channel and has sent a message.
- *Stable* means that nothing failed or was lost, and that 95 % of the deliveries take less than four
  times as long as with the fewest people, or less than 50 ms more.
- A client that is connected, one that writes and one in a call are different loads. This is about
  the first two.
- `--strict` fails if anything was refused, lost or doubled. CI uses it for a run of a few seconds.

## Database

Goes through the writer and the readers of the server itself (`crates/store`), queue and batches
included: one person who writes, 64 who write, one and 64 who read, both together, and both during a
backup.

| Number | What |
|---|---|
| `waitForWriterMs` | in the queue, until the change begins |
| `changeMs` | the change itself |
| `storeMs` | from there until it is stored, with everything else that is in the same transaction |
| `writeMs` | all three |
| `changesPerTransaction` | how many are stored at once |
| `backup.ms` | how long the backup takes meanwhile |

The run fails if a message is missing or there are too many, if a change that cannot be made harms
others in its transaction, or if a backup does not open elsewhere with everything in it. Prepare 50,000
and 200,000 messages to see what size costs; a million works too. The temporary directory decides
which disk is measured.

## Calls

People are the real client in headless Chrome, each with a session of their own. A program in between
stands for the network.

| Option | Usual | What |
|---|---|---|
| `--people`, `--rooms` | 2, 1 | people in each call, and calls |
| `--workers` | 1 | media workers |
| `--sends` | `voice` | `voice`, `camera` (everybody, 1280x720 at 30) or `screen` (one, 1920x1080 at 60), or `camera+screen` |
| `--loss` | 0 | percent of the packets, each way |
| `--delay`, `--jitter` | 0, 0 | milliseconds, each way |
| `--kbps` | 0 | what fits through to each person; 0 is everything |
| `--port` | 50000 | the first port for media |

- Every other person has a small window and so asks for smaller pictures.
- `sound.madeUpPercent` is what the browser had to invent because it was missing. It is what a loss
  sounds like, while `lostPercent` is before repairs.
- `media` has the processor and the memory of the program behind each port.
- Chrome encodes and decodes for everybody here. That needs far more than the server does, and limits
  how many people fit.

`recovery` ends the program of a worker with `SIGABRT`, as mediasoup does when it gives up, `--failures`
times (20) and `--pause` seconds apart (10). `recoveredMs` is from then until the last person hears
everybody again. Calls on other workers have to go on: `healthyCut` counts people there with a gap in
what they heard, and `healthyNegotiations` what was connected or negotiated again. Calls that lose two
workers within a minute are held back on purpose (see [voice](../docs/systems/voice.md#workers)), so
use `--pause 60` for failures that have nothing to do with each other. To end `veyvox-media` as a whole
tests something else: the server that starts it again.

## Sharing the screen during a game

The goal is a share of 1920x1080 at 60 FPS that costs less than 5 % of the average FPS, on a computer
with a video encoder. That takes a real game:

1. Pick a scene that can be repeated, and fix the settings of the game and the energy plan. Leave V-Sync
   and frame limits off, because a limit hides the cost. Write down GPU, driver and display rate.
2. Join a call. A second device watches with a window of at least 1920x1080, in both conditions. Only
   the share is different.
3. Capture the scene without a share, then with it, for the same time:
   `PresentMon.exe --process_name game.exe --timed 60 --terminate_after_timed --output_file without1.csv`.
   Take three pairs or more, and change the order from pair to pair.
4. During each share, record on the watching device: signal icon, *Stats recording*, *Copy JSON*. Look
   on the sharing one whether the encoder is in hardware. That a GPU plays a codec does not mean that it
   encodes it.
5. Compare. Files are pairs, the one without a share first:

   ```bash
   node benchmarks/bench.mjs game --gpu "RX 6700 XT, driver 1.2" --codec h264 --process game.exe \
     --receiver viewer1.json,viewer2.json,viewer3.json \
     without1.csv with1.csv without2.csv with2.csv without3.csv with3.csv
   ```

The median of `100 × (without − with) / without` decides, and pairs over the target are counted. Without
recordings of the viewer, or if they got less than 1920x1080 at 60 FPS, the result is inconclusive: a
cheap share that arrives reduced proves nothing. Start with H.264, and use one command for each codec.

## Two versions

Build both, each in a checkout of its own, and prepare the data once. `BENCH_PROGRAMS` names the
directory of the programs, `BENCH_HELPER` the program that made the data, and `BENCH_COMMIT` what the
report calls the version:

```bash
BENCH_PROGRAMS=/src/old/target/release BENCH_HELPER=$PWD/target/release/examples/benchmark \
  BENCH_COMMIT=v1.19.0-beta-1 node benchmarks/bench.mjs chat --data /tmp/veyvox-50k --out old
node benchmarks/bench.mjs chat --data /tmp/veyvox-50k --out new
node benchmarks/bench.mjs compare old/result.json new/result.json
```

Versions before 1.19 have another server, another database and other media. This tool does not run them.

## Windows

The media program runs in WSL, and the rest on Windows. `MEDIA_PROGRAM` is a file that starts it there:

```bat
@echo off
wsl.exe -d Ubuntu -- env MEDIA_PORT=%MEDIA_PORT% MEDIA_WORKERS=%MEDIA_WORKERS% MEDIA_PUBLIC_HOST=%MEDIA_PUBLIC_HOST% /path/to/veyvox-media
```

Set `BENCH_MEDIA_SHELL` to `wsl.exe -d Ubuntu --` and `BENCH_MEDIA_HOST` to the address that `hostname -I`
says there. If Windows keeps port 50000 for itself, choose another one with `--port`.

A clock that runs wrong inside WSL makes the server believe that the network is narrow: pictures arrive
small and with few frames, although nothing is lost.

## In Docker

The tool starts the programs directly, which leaves out Docker, Caddy and the network between them. An
instance in Compose has one worker. To try two there, set `MEDIA_WORKERS=2`, `MEDIA_PORT=50000` and
`MEDIA_PORT_LAST=50001`, check with `docker compose config` that both ports are published for UDP and
TCP, and look in the log for the ports that the media program uses. Never do this to an instance people use.

## Where the old tools went

| Until 1.18 | Now |
|---|---|
| `scripts/load/seed.mjs` | `bench.mjs prepare` |
| `scripts/load/ws.k6.js` | `bench.mjs chat`, `chat/chat.k6.mjs` |
| `scripts/load/sqlite-bench.mjs` | `bench.mjs database`: it measured SQLite alone, this measures the store of the server |
| `scripts/screen-share-benchmark.mjs` | `bench.mjs game` |

## In this directory

| | |
|---|---|
| `bench.mjs`, `lib/` | commands, data, servers, reports |
| `chat/`, `calls/`, `game/`, `database.mjs` | the benchmarks |
| `tests/` | run by `pnpm test:tooling` |
| `../crates/server/examples/benchmark/` | what has to be Rust: the data, the load on the database, the simulated network |
