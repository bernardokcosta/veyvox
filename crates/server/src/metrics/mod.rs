//! Numbers for Prometheus, only if the operator wants them.
//!
//! They have a port of their own and are no path of the server, so that no proxy in
//! front of it shows them by accident. Every label is one of a few known words: never
//! an id, a name, an address or a path somebody sent.

mod listener;
mod process;
mod text;

use std::{
    collections::BTreeMap,
    net::IpAddr,
    path::Path,
    sync::Arc,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use axum::http::{Method, StatusCode};
use parking_lot::Mutex;
use serde::Deserialize;
use veyvox_protocol::media::Workers;
use veyvox_store::backups::{Backup, Reason};

pub use self::listener::serve;
use self::text::{Family, Kind, Label, Text};
use crate::Server;

/// Where to serve them, and to whom.
#[derive(Debug, Clone)]
pub struct MetricsSettings {
    /// The address.
    pub host: IpAddr,
    /// The port.
    pub port: u16,
    /// What whoever asks has to know. Without one, everybody on this machine may.
    pub token: Option<String>,
}

/// Seconds a request took at most, for each of the groups it is counted in.
const BUCKETS: [f64; 8] = [0.005, 0.025, 0.1, 0.25, 0.5, 1.0, 2.5, 10.0];
/// The same for calls whose worker ended, until another one carried them.
const RECOVERY_BUCKETS: [f64; 8] = [0.1, 0.5, 1.0, 2.5, 5.0, 10.0, 30.0, 60.0];

/// What the server counts about itself. Counts nothing if metrics are off.
#[derive(Clone, Default)]
pub struct Metrics(Option<Arc<Counted>>);

struct Counted {
    since: SystemTime,
    events: Mutex<BTreeMap<String, u64>>,
    requests: Mutex<BTreeMap<Series, Durations>>,
    backups: Mutex<ScheduledBackups>,
    media: Mutex<Media>,
}

/// Requests that are counted together.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct Series {
    method: &'static str,
    route: String,
    status: &'static str,
}

/// How often something took how long. `limits` are the same every time.
#[derive(Debug, Default)]
struct Durations {
    buckets: [u64; BUCKETS.len()],
    seconds: f64,
    count: u64,
}

impl Durations {
    fn add(&mut self, limits: &[f64; BUCKETS.len()], duration: Duration) {
        let seconds = duration.as_secs_f64();
        if let Some(bucket) = limits.iter().position(|limit| seconds <= *limit) {
            self.buckets[bucket] += 1;
        }
        self.seconds += seconds;
        self.count += 1;
    }

    fn write(&self, family: &mut Family<'_>, limits: &[f64; BUCKETS.len()], labels: &[Label<'_>]) {
        let mut write_bucket = |limit: &str, count| {
            let labels: Vec<_> = labels.iter().copied().chain([("le", limit)]).collect();
            family.sample("_bucket", &labels, count);
        };

        let mut count = 0;
        for (limit, more) in limits.iter().zip(self.buckets) {
            count += more;
            write_bucket(&limit.to_string(), count);
        }
        write_bucket("+Inf", self.count);
        family.sample("_sum", labels, self.seconds);
        family.sample("_count", labels, self.count);
    }
}

/// What `veyvox-media` said about itself.
#[derive(Debug, Default)]
struct Media {
    workers: Workers,
    recoveries: Durations,
}

#[derive(Debug, Default)]
struct ScheduledBackups {
    made: u64,
    failed: u64,
    last: Option<Duration>,
}

impl Metrics {
    pub(crate) fn new(is_on: bool) -> Self {
        Self(is_on.then(|| {
            Arc::new(Counted {
                since: SystemTime::now(),
                events: Mutex::default(),
                requests: Mutex::default(),
                backups: Mutex::default(),
                media: Mutex::default(),
            })
        }))
    }

    /// Counts an event of a client that was understood, so its name is a known one.
    pub(crate) fn count_event(&self, text: &str) {
        #[derive(Deserialize)]
        struct Named {
            r#type: String,
        }

        if let Some(counted) = &self.0
            && let Ok(Named { r#type }) = serde_json::from_str(text)
        {
            *counted.events.lock().entry(r#type).or_default() += 1;
        }
    }

    /// Counts a request. `route` is the one in the code, never what somebody sent.
    pub(crate) fn count_request(
        &self,
        method: &Method,
        route: &str,
        status: StatusCode,
        duration: Duration,
    ) {
        let Some(counted) = &self.0 else {
            return;
        };

        let series = Series {
            method: known_method(method),
            route: route.to_owned(),
            status: class(status),
        };
        let mut requests = counted.requests.lock();
        requests.entry(series).or_default().add(&BUCKETS, duration);
    }

    /// Keeps how the workers for calls do.
    pub(crate) fn set_media_workers(&self, workers: Workers) {
        if let Some(counted) = &self.0 {
            counted.media.lock().workers = workers;
        }
    }

    /// Without the program for calls none of its workers carries any.
    pub(crate) fn media_stopped(&self) {
        if let Some(counted) = &self.0 {
            counted.media.lock().workers.available = 0;
        }
    }

    /// Counts a call that goes on after its worker ended.
    pub(crate) fn count_media_recovery(&self, duration: Duration) {
        if let Some(counted) = &self.0 {
            let mut media = counted.media.lock();
            media.recoveries.add(&RECOVERY_BUCKETS, duration);
        }
    }

    /// Counts a backup that was made because it was time, or was not.
    pub(crate) fn count_backup(&self, is_made: bool, duration: Duration) {
        let Some(counted) = &self.0 else {
            return;
        };

        let mut backups = counted.backups.lock();
        if is_made {
            backups.made += 1;
            backups.last = Some(duration);
        } else {
            backups.failed += 1;
        }
    }

    /// All numbers there are. Looks at files.
    fn write(&self, server: &Server) -> String {
        let mut text = Text::default();
        let Some(counted) = &self.0 else {
            return text.finish();
        };

        text.family("veyvox_build_info", Kind::Gauge, "Running version.")
            .sample("", &[("version", &server.app.settings.release.version)], 1);
        write_clients(&mut text, server, &counted.events.lock());
        write_requests(&mut text, &counted.requests.lock());
        write_process(&mut text, counted.since);
        write_database(&mut text, server);
        write_games(&mut text, server);
        write_media(&mut text, &counted.media.lock());
        write_backups(
            &mut text,
            &server.config.backups.copies().list().unwrap_or_default(),
            &counted.backups.lock(),
        );
        text.finish()
    }
}

fn write_clients(text: &mut Text, server: &Server, events: &BTreeMap<String, u64>) {
    let (connections, accounts) = server.app.hub.connected();
    text.number(
        "veyvox_ws_connections",
        Kind::Gauge,
        "Authenticated WebSocket connections.",
        connections,
    );
    text.number(
        "veyvox_ws_connected_users",
        Kind::Gauge,
        "Accounts with at least one WebSocket connection.",
        accounts,
    );
    text.number(
        "veyvox_ws_sessions",
        Kind::Gauge,
        "Sessions, also those whose client is about to connect again.",
        server.app.hub.count().0,
    );

    let mut family = text.family(
        "veyvox_ws_events_total",
        Kind::Counter,
        "Messages received on authenticated WebSockets, by type.",
    );
    for (name, count) in events {
        family.sample("", &[("type", name)], count);
    }
}

fn write_requests(text: &mut Text, requests: &BTreeMap<Series, Durations>) {
    let mut family = text.family(
        "veyvox_http_request_duration_seconds",
        Kind::Histogram,
        "HTTP request duration by route template.",
    );
    for (series, durations) in requests {
        let labels = [
            ("method", series.method),
            ("route", &series.route),
            ("status", series.status),
        ];
        durations.write(&mut family, &BUCKETS, &labels);
    }
}

fn write_process(text: &mut Text, since: SystemTime) {
    if let Some(seconds) = process::cpu_seconds() {
        text.number(
            "process_cpu_seconds_total",
            Kind::Counter,
            "User and system CPU time.",
            seconds,
        );
    }
    if let Some(bytes) = process::resident_bytes() {
        text.number(
            "process_resident_memory_bytes",
            Kind::Gauge,
            "Resident memory.",
            bytes,
        );
    }
    text.number(
        "process_start_time_seconds",
        Kind::Gauge,
        "Process start, Unix time.",
        unix_time(since),
    );
}

fn write_database(text: &mut Text, server: &Server) {
    let database = &server.config.database;
    let mut log = database.clone().into_os_string();
    log.push("-wal");
    text.number(
        "veyvox_db_size_bytes",
        Kind::Gauge,
        "SQLite database file size.",
        size(database),
    );
    text.number(
        "veyvox_db_wal_size_bytes",
        Kind::Gauge,
        "SQLite write-ahead log file size.",
        size(Path::new(&log)),
    );

    let stats = server.app.store.stats();
    text.number(
        "veyvox_db_writes_total",
        Kind::Counter,
        "Changes made by the writer.",
        stats.changes,
    );
    text.number(
        "veyvox_db_transactions_total",
        Kind::Counter,
        "Transactions the changes were stored in.",
        stats.transactions,
    );
    text.number(
        "veyvox_db_writes_waiting",
        Kind::Gauge,
        "Changes waiting for the writer.",
        stats.waiting_changes,
    );
    text.number(
        "veyvox_db_reads_total",
        Kind::Counter,
        "Reads made.",
        stats.reads,
    );
    text.number(
        "veyvox_db_reads_waiting",
        Kind::Gauge,
        "Reads waiting for a connection.",
        stats.waiting_reads,
    );
    text.number(
        "veyvox_db_readers_busy",
        Kind::Gauge,
        "Connections reading now.",
        stats.busy_readers,
    );
}

fn write_games(text: &mut Text, server: &Server) {
    let games = server.app.games.counts();
    text.number(
        "veyvox_game_plugin_starts_total",
        Kind::Counter,
        "Server parts of games started, trial starts included.",
        games.starts,
    );
    text.number(
        "veyvox_game_plugin_crashes_total",
        Kind::Counter,
        "Server parts of games that ended by themselves.",
        games.crashes,
    );
    text.number(
        "veyvox_game_plugins_running",
        Kind::Gauge,
        "Server parts of games that run now.",
        games.running,
    );
    text.number(
        "veyvox_game_rooms",
        Kind::Gauge,
        "Rooms of games that are open now.",
        games.rooms,
    );
}

fn write_media(text: &mut Text, media: &Media) {
    let workers = &media.workers;
    text.number(
        "veyvox_media_workers",
        Kind::Gauge,
        "Workers for calls there should be.",
        workers.total,
    );
    text.number(
        "veyvox_media_workers_available",
        Kind::Gauge,
        "Workers that carry calls now.",
        workers.available,
    );
    text.number(
        "veyvox_media_worker_starts_total",
        Kind::Counter,
        "Workers started, also those that did not get far.",
        workers.starts,
    );
    text.number(
        "veyvox_media_worker_failures_total",
        Kind::Counter,
        "Workers that carried calls and ended by themselves.",
        workers.failures,
    );
    text.number(
        "veyvox_media_calls_interrupted_total",
        Kind::Counter,
        "Calls interrupted because their worker ended.",
        workers.interrupted_calls,
    );

    let mut family = text.family(
        "veyvox_media_recovery_seconds",
        Kind::Histogram,
        "How long an interrupted call was without a worker.",
    );
    media.recoveries.write(&mut family, &RECOVERY_BUCKETS, &[]);
}

/// `copies` are the ones on the disk, the newest first, also of other programs and of
/// before the server started.
fn write_backups(text: &mut Text, copies: &[Backup], scheduled: &ScheduledBackups) {
    let newest = |reason| copies.iter().find(|copy| copy.reason == reason);
    let newest: Vec<_> = Reason::ALL.into_iter().filter_map(newest).collect();

    let mut family = text.family(
        "veyvox_backup_last_success_timestamp_seconds",
        Kind::Gauge,
        "Newest snapshot on disk by reason, Unix time.",
    );
    for copy in &newest {
        let made_at = unix_time(copy.made_at);
        family.sample("", &[("reason", copy.reason.as_str())], made_at);
    }
    let mut family = text.family(
        "veyvox_backup_last_size_bytes",
        Kind::Gauge,
        "Size of the newest snapshot on disk by reason.",
    );
    for copy in &newest {
        family.sample("", &[("reason", copy.reason.as_str())], copy.bytes);
    }

    let mut family = text.family(
        "veyvox_backup_scheduled_total",
        Kind::Counter,
        "Scheduled snapshots finished since start, by result.",
    );
    family.sample("", &[("result", "success")], scheduled.made);
    family.sample("", &[("result", "failure")], scheduled.failed);
    if let Some(duration) = scheduled.last {
        text.number(
            "veyvox_backup_scheduled_duration_seconds",
            Kind::Gauge,
            "Duration of the last successful scheduled snapshot.",
            duration.as_secs_f64(),
        );
    }
}

fn known_method(method: &Method) -> &'static str {
    ["GET", "HEAD", "POST", "PUT", "PATCH", "DELETE", "OPTIONS"]
        .into_iter()
        .find(|known| method == known)
        .unwrap_or("OTHER")
}

const fn class(status: StatusCode) -> &'static str {
    match status.as_u16() / 100 {
        1 => "1xx",
        2 => "2xx",
        3 => "3xx",
        4 => "4xx",
        5 => "5xx",
        _ => "other",
    }
}

/// The size of a file, or 0 if there is none: the log of the database comes and goes.
fn size(path: &Path) -> u64 {
    path.metadata().map_or(0, |metadata| metadata.len())
}

fn unix_time(time: SystemTime) -> u64 {
    time.duration_since(UNIX_EPOCH)
        .map_or(0, |duration| duration.as_secs())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requests_are_counted_by_how_long_they_took() {
        let metrics = Metrics::new(true);
        for milliseconds in [1, 90, 20_000] {
            metrics.count_request(
                &Method::GET,
                "/api/spaces/:id",
                StatusCode::NOT_FOUND,
                Duration::from_millis(milliseconds),
            );
        }

        let mut text = Text::default();
        write_requests(&mut text, &metrics.0.unwrap().requests.lock());

        let text = text.finish();
        let labels = r#"method="GET",route="/api/spaces/:id",status="4xx""#;
        for (limit, count) in [
            ("0.005", 1),
            ("0.025", 1),
            ("0.1", 2),
            ("10", 2),
            ("+Inf", 3),
        ] {
            let line = format!(
                "veyvox_http_request_duration_seconds_bucket{{{labels},le=\"{limit}\"}} {count}\n"
            );
            assert!(text.contains(&line), "no {line} in {text}");
        }
        assert!(
            text.contains(&format!("_sum{{{labels}}} 20.091\n")),
            "{text}"
        );
        assert!(text.contains(&format!("_count{{{labels}}} 3\n")), "{text}");
    }

    #[test]
    fn the_newest_backup_of_each_kind_is_shown() {
        let copy = |reason, seconds, bytes| Backup {
            path: "copy.db".into(),
            reason,
            bytes,
            made_at: UNIX_EPOCH + Duration::from_secs(seconds),
        };
        let copies = [
            copy(Reason::Scheduled, 9, 3),
            copy(Reason::Manual, 8, 2),
            copy(Reason::Scheduled, 7, 1),
        ];

        let mut text = Text::default();
        write_backups(&mut text, &copies, &ScheduledBackups::default());

        let text = text.finish();
        for line in [
            "veyvox_backup_last_success_timestamp_seconds{reason=\"scheduled\"} 9\n",
            "veyvox_backup_last_success_timestamp_seconds{reason=\"manual\"} 8\n",
            "veyvox_backup_last_size_bytes{reason=\"scheduled\"} 3\n",
            "veyvox_backup_scheduled_total{result=\"success\"} 0\n",
        ] {
            assert!(text.contains(line), "no {line} in {text}");
        }
        assert!(!text.contains("duration"), "{text}");
    }

    #[test]
    fn nothing_is_counted_while_metrics_are_off() {
        let metrics = Metrics::new(false);

        metrics.count_event(r#"{"type":"ping"}"#);
        metrics.count_backup(true, Duration::ZERO);

        assert!(metrics.0.is_none());
    }

    #[test]
    fn without_the_program_for_calls_none_of_its_workers_is_available() {
        let metrics = Metrics::new(true);
        metrics.set_media_workers(Workers {
            total: 2,
            available: 2,
            starts: 3,
            failures: 1,
            interrupted_calls: 4,
        });
        metrics.count_media_recovery(Duration::from_millis(1200));
        metrics.media_stopped();

        let mut text = Text::default();
        write_media(&mut text, &metrics.0.unwrap().media.lock());

        let text = text.finish();
        for line in [
            "veyvox_media_workers 2\n",
            "veyvox_media_workers_available 0\n",
            "veyvox_media_worker_starts_total 3\n",
            "veyvox_media_worker_failures_total 1\n",
            "veyvox_media_calls_interrupted_total 4\n",
            "veyvox_media_recovery_seconds_bucket{le=\"1\"} 0\n",
            "veyvox_media_recovery_seconds_bucket{le=\"2.5\"} 1\n",
            "veyvox_media_recovery_seconds_count 1\n",
        ] {
            assert!(text.contains(line), "no {line} in {text}");
        }
    }
}
