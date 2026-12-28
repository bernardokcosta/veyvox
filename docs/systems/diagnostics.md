# Diagnostics and metrics

For the operator: a log of what went wrong on the server and in the clients, which can be shown to
somebody who helps, and numbers for Prometheus. Both stay on the instance. No usage data leaves the
server: there is no telemetry, and clients report only to the server that serves them.

## Privacy

A record holds only words from fixed lists and numbers within limits. It never holds a message,
name, address, account or item id, URL, search term or local path.

- Of a client report, anything else is left out.
- Parts of a route that are not fixed words become `:id`; query and fragment are cut.
- Stack frames are file name, line and column only.
- Of what the server logs or where it panics, only the level and `file:line` of the code are kept,
  never the text.

The normal server log (stdout) is a different thing. A CSP report is written there as the browser
sent it (up to 4096 characters, with the user agent).

## Client reports

`POST /api/diagnostics`, public, so that failures before sign-in can be reported.
`{events: [1 to 10 events]}`, at most 16 KiB. Success is `204`.

An event needs:

- `event`: `runtime-error`, `unhandled-rejection`, `console-error`, `console-warning`, `api-failed`,
  `ws-error`, `ws-closed`, `ws-reconnect`, `voice-state`, `voice-connect-failed`,
  `voice-device-failed`, `voice-track-failed`, `voice-data-invalid`, `desktop-recovery`,
  `desktop-update`, `desktop-keybind`
- `subsystem`: `app`, `api`, `websocket`, `voice`, `desktop`, `server`, `security`
- `level`: `info`, `warning`, `error`

and may have `version`, `desktopVersion`, `client` (`web`, `desktop`), `at`, `count`, `status`,
`reason`, `attempt`, `durationMs`, `method`, `route`, `state`, `directive`, `errorName`, `errorCode`
(a wire `ErrorCode`, a known network code or `REACT_<n>`) and up to 8 `frames`. A field that does
not fit is dropped silently.

One bad event (unknown `event`, `subsystem` or `level`), an empty list or a body that is too large
refuses the whole request with `400 validation_failed`. Limits, both `429 rate_limited`: 12 requests
a minute per address, and 256 KiB of events a minute for all clients together.

`POST /api/csp-report` takes what browsers send about the
[content policy](web-security.md), with any content type. It reads the first 16 KiB, keeps the
broken directive and answers `204` whatever arrived (200 a minute per address).

### What clients must keep to

- The word lists exist twice: `packages/shared/src/diagnostics.ts` and
  `crates/server/src/diagnostics/record.rs`. Change both. An event name the server does not know
  makes it refuse the whole batch; other unknown words are lost. A new fixed path part needs to be
  in both, or it shows as `:id`.
- The web client (`utils/diagnostics.ts`) sends to its own origin only, without cookies or token,
  and stores nothing on the device. It keeps at most 100 events in memory for 5 minutes, merges
  repeats, tries three times, never reports its own failures, and stops for the page after a 404 or
  410.

## Server records

The server records its start and stop, its warnings, errors and panics (and its own info messages),
requests that fail with 5xx or take a second or longer (method, route template, status, duration),
CSP violations, and the accepted client reports. Each line is JSON with `receivedAt` (server time)
and `source` (`client` or `server`). Client reports are hints, not proof of anything.

`GET /api/admin/diagnostics` (admins) answers
`{diagnostics: {bytes, maxBytes, files, dropped, writeFailures, available}}`. No route reads the
records; the operator reads the files.

## On disk

- `diagnostics/` beside the database, files `diagnostics-<number>.jsonl`.
- At most 4,500,000,000 bytes in total; files of 25,000,000 bytes; a record at most 16 KiB. The
  oldest file goes first.
- The directory is 0700 and new files 0600 (Unix). Links are refused. Nothing else may write there,
  also not a second server.
- Writing never slows a request: one thread writes from a queue of 1024, and more is dropped and
  counted. After a write failure nothing more is written until a restart.

The budget leaves room for container logs: [docker-compose.yml](../../docker-compose.yml) keeps
3 files of 50,000,000 bytes per service, which together with the records stays below 5 GB. Other
setups have to limit stdout themselves.

## Metrics

Off without `METRICS_PORT`. Served as `GET /metrics` on a port of their own, so that no proxy in
front of the server shows them by accident.

| Variable | Meaning |
|---|---|
| `METRICS_PORT` | the port; 0 is off; it must differ from `PORT` |
| `METRICS_HOST` | default `127.0.0.1` |
| `METRICS_TOKEN` | if set, asked for as `Authorization: Bearer <token>` |

A host that is not loopback needs a token of at least 32 characters, or the server does not start.
If the port is taken, the server runs without metrics.

| Family | Labels |
|---|---|
| `veyvox_build_info` | `version` |
| `veyvox_ws_connections`, `veyvox_ws_connected_users`, `veyvox_ws_sessions` | |
| `veyvox_ws_events_total` | `type` |
| `veyvox_http_request_duration_seconds` (histogram) | `method`, `route`, `status` (`2xx` ...) |
| `process_cpu_seconds_total`, `process_resident_memory_bytes` (Linux only) | |
| `process_start_time_seconds` | |
| `veyvox_db_size_bytes`, `veyvox_db_wal_size_bytes` | |
| `veyvox_db_writes_total`, `veyvox_db_transactions_total`, `veyvox_db_reads_total` | |
| `veyvox_db_writes_waiting`, `veyvox_db_reads_waiting`, `veyvox_db_readers_busy` | |
| `veyvox_media_workers`, `veyvox_media_workers_available` | |
| `veyvox_media_worker_starts_total`, `veyvox_media_worker_failures_total`, `veyvox_media_calls_interrupted_total` | |
| `veyvox_media_recovery_seconds` (histogram) | |
| `veyvox_backup_last_success_timestamp_seconds`, `veyvox_backup_last_size_bytes` | `reason` |
| `veyvox_backup_scheduled_total` | `result` |
| `veyvox_backup_scheduled_duration_seconds` | |

Labels are only fixed words: `route` is the template (`/api/spaces/:id`), `unmatched` or `static`,
never a path somebody sent. `/ws` is not in the histogram. The two "last" backup families come from
the files on disk, so they also see copies made by `veyvox backup` or before the start.

## Where it is

| Path | What |
|---|---|
| `crates/server/src/diagnostics/` | what a record may say, files, log capture |
| `crates/server/src/http/reports.rs` | the report routes |
| `crates/server/src/http/observe.rs` | slow and failed requests, request numbers |
| `crates/server/src/metrics/` | the metrics port |
| `packages/shared/src/diagnostics.ts`, `packages/web/src/utils/diagnostics.ts` | the client side |
