//! What went wrong here and in the clients, for an operator who asks for help: files
//! next to the database that can be shown to somebody, because nothing in them is about
//! a person.

mod failures;
mod layer;
mod record;
mod segments;

use std::{
    io,
    path::{Path, PathBuf},
    sync::{
        Arc,
        mpsc::{Receiver, SyncSender, TrySendError, sync_channel},
    },
    thread,
    time::{Duration, Instant},
};

use parking_lot::Mutex;
use serde::Serialize;
use veyvox_protocol::admin::KnownFailures;
use veyvox_services::{Refusal, clock};

use self::segments::{Problem, Segments};
pub use self::{
    layer::{REPORTS, Recorder, record_panics},
    record::{Event, Level},
    segments::Room,
};

/// Records that wait to be written. More than that is a storm, and the ones before it
/// say what it is about.
const QUEUE: usize = 1024;
/// How much clients may report, all of them together.
const REPORTED_BYTES: usize = 256 * 1024;
const REPORTED_WITHIN: Duration = Duration::from_mins(1);
/// How long to wait for the last records when the server ends.
const PATIENCE: Duration = Duration::from_secs(2);

/// Who says so.
#[derive(Debug, Clone, Copy, Serialize)]
#[serde(rename_all = "lowercase")]
#[expect(missing_docs, reason = "the names say it")]
pub enum Source {
    Client,
    Server,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Record<'a> {
    received_at: i64,
    source: Source,
    #[serde(flatten)]
    event: &'a Event,
}

/// How the log is.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Stats {
    /// How much there is.
    pub bytes: u64,
    /// How much there can be.
    pub max_bytes: u64,
    /// How many files there are.
    pub files: usize,
    /// Records that were not written since the server started.
    pub dropped: u64,
    /// How often writing failed.
    pub write_failures: u64,
    /// Whether anything can be written.
    pub available: bool,
}

enum Message {
    Line(Vec<u8>),
    Flush(SyncSender<()>),
}

/// The log. Cheap to clone; all clones are the same. Writing never waits.
#[derive(Clone)]
pub struct Diagnostics {
    directory: Arc<Path>,
    queue: SyncSender<Message>,
    stats: Arc<Mutex<Stats>>,
    reported: Arc<Mutex<Window>>,
}

struct Window {
    started: Instant,
    bytes: usize,
}

impl Diagnostics {
    /// Opens the log in a directory. If that fails the server runs without one, and
    /// the numbers say so.
    #[must_use]
    pub fn start(directory: PathBuf, room: Room) -> Self {
        let (queue, messages) = sync_channel(QUEUE);
        let stats = Arc::new(Mutex::new(Stats {
            max_bytes: room.total,
            ..Stats::default()
        }));

        let shared = stats.clone();
        let kept = Arc::from(directory.as_path());
        let started = thread::Builder::new()
            .name("diagnostics".to_owned())
            .spawn(move || write_all(directory, room, &messages, &shared));
        if started.is_err() {
            stats.lock().write_failures += 1;
        }

        Self {
            directory: kept,
            queue,
            stats,
            reported: Arc::new(Mutex::new(Window {
                started: Instant::now(),
                bytes: 0,
            })),
        }
    }

    /// Writes down that something happened.
    pub fn record(&self, source: Source, event: &Event) {
        let record = Record {
            received_at: clock::now(),
            source,
            event,
        };
        let Ok(mut line) = serde_json::to_vec(&record) else {
            return;
        };
        line.push(b'\n');

        if let Err(TrySendError::Full(_) | TrySendError::Disconnected(_)) =
            self.queue.try_send(Message::Line(line))
        {
            self.stats.lock().dropped += 1;
        }
    }

    /// Lets clients report so many bytes, until there were too many in a minute.
    ///
    /// # Errors
    ///
    /// Refuses with `rate_limited`, and how long that minute still takes.
    pub fn admit(&self, bytes: usize) -> Result<(), Refusal> {
        let mut window = self.reported.lock();
        let elapsed = window.started.elapsed();
        if elapsed >= REPORTED_WITHIN {
            *window = Window {
                started: Instant::now(),
                bytes: 0,
            };
        }

        if window.bytes + bytes > REPORTED_BYTES {
            let wait = REPORTED_WITHIN.saturating_sub(elapsed).as_millis();
            return Err(Refusal::too_fast(u64::try_from(wait).unwrap_or(u64::MAX)));
        }
        window.bytes += bytes;
        Ok(())
    }

    /// How the log is.
    #[must_use]
    pub fn stats(&self) -> Stats {
        self.stats.lock().clone()
    }

    /// What went wrong lately. It reads files, so it is not for a thread that has to go on.
    ///
    /// # Errors
    ///
    /// Fails if they cannot be read.
    pub fn failures(&self) -> io::Result<KnownFailures> {
        self.flush();
        failures::known(&self.directory)
    }

    /// Waits until everything from before is written, but not for long.
    pub fn flush(&self) {
        let (done, written) = sync_channel(1);
        if self.queue.try_send(Message::Flush(done)).is_ok() {
            // An error means that it took too long.
            let _ = written.recv_timeout(PATIENCE);
        }
    }
}

/// Writes what comes until nobody can send any more.
fn write_all(directory: PathBuf, room: Room, messages: &Receiver<Message>, stats: &Mutex<Stats>) {
    let mut segments = Segments::open(directory, room).ok();
    show(segments.as_ref(), stats);

    for message in messages {
        match message {
            Message::Line(line) => {
                write(&mut segments, &line, stats);
                show(segments.as_ref(), stats);
            }
            // Whoever asked may no longer wait.
            Message::Flush(done) => drop(done.try_send(())),
        }
    }
}

/// Writes a line. After a failure nothing is written until the server starts again:
/// nobody knows how much of the line there is, or who else changed the files.
fn write(segments: &mut Option<Segments>, line: &[u8], stats: &Mutex<Stats>) {
    let result = segments.as_mut().map(|segments| segments.append(line));
    if matches!(result, Some(Ok(()))) {
        return;
    }

    stats.lock().dropped += 1;
    if let Some(Err(Problem::Files(_))) = result {
        stats.lock().write_failures += 1;
        *segments = None;
    }
}

fn show(segments: Option<&Segments>, stats: &Mutex<Stats>) {
    let mut stats = stats.lock();
    if segments.is_none() && stats.available {
        // What is there stays there.
        stats.available = false;
    }
    if let Some(segments) = segments {
        stats.available = true;
        stats.bytes = segments.bytes();
        stats.files = segments.count();
    }
}

#[cfg(test)]
mod tests {
    use tempfile::TempDir;

    use super::*;

    #[test]
    fn a_record_says_when_and_who() {
        let directory = TempDir::new().unwrap();
        let log = Diagnostics::start(directory.path().join("log"), Room::default());

        log.record(Source::Server, &Event::started("2.0.0"));
        log.flush();

        let text = std::fs::read_to_string(
            directory
                .path()
                .join("log/diagnostics-000000000000000.jsonl"),
        );
        let record: serde_json::Value = serde_json::from_str(&text.unwrap()).unwrap();
        assert!(record["receivedAt"].is_i64());
        assert_eq!(record["source"], "server");
        assert_eq!(record["event"], "server-started");
        assert_eq!(record["version"], "2.0.0");
        let stats = log.stats();
        assert!(stats.available);
        assert_eq!((stats.files, stats.dropped), (1, 0));
    }

    #[test]
    fn a_log_that_cannot_be_written_only_counts() {
        let directory = TempDir::new().unwrap();
        let file = directory.path().join("log");
        std::fs::write(&file, "a file").unwrap();
        let log = Diagnostics::start(file, Room::default());

        log.record(Source::Server, &Event::stopped());
        log.flush();

        let stats = log.stats();
        assert!(!stats.available);
        assert_eq!(stats.dropped, 1);
    }

    #[test]
    fn clients_report_only_so_much_in_a_minute() {
        let directory = TempDir::new().unwrap();
        let log = Diagnostics::start(directory.path().to_owned(), Room::default());

        log.admit(REPORTED_BYTES).unwrap();
        let refused = log.admit(1).unwrap_err();

        assert!((55..=60).contains(&refused.retry_after.unwrap()));
        let Some(started) = Instant::now().checked_sub(REPORTED_WITHIN) else {
            return;
        };
        log.reported.lock().started = started;
        log.admit(1).unwrap();
    }
}
