//! The database under load, through the one writer and the readers of the server.
//!
//! What a message costs on its way is taken apart: how long it waits for the writer,
//! how long the change itself takes, and how long until it is stored for good.

use std::{
    fs,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicU32, AtomicUsize, Ordering},
    },
    time::{Duration, Instant},
};

use anyhow::{Result, ensure};
use serde_json::{Value, json};
use tokio::{task::JoinSet, time::sleep};
use veyvox_domain::ids::{ConversationId, MessageId, UserId};
use veyvox_services::{App, clock, messages::history::Page};
use veyvox_store::{Options, Store, StoreError};

use crate::{
    prepare::{Numbers, Row, text},
    samples::{Samples, milliseconds},
};

/// People who write, or read, at the same time.
const AT_ONCE: usize = 64;
/// Changes that are sent together to have one that fails among them.
const WITH_A_BAD_ONE: usize = 100;

/// What everybody in a benchmark shares.
struct Lab {
    app: App,
    directory: PathBuf,
    people: Vec<UserId>,
    channels: Vec<ConversationId>,
    /// Messages there should be.
    expected: AtomicUsize,
    /// Gives everybody who writes or reads numbers of their own.
    seed: AtomicU32,
    warm_up: Duration,
    duration: Duration,
}

/// What is going on during a measurement.
#[derive(Clone, Copy)]
struct Load {
    writers: usize,
    readers: usize,
    has_backup: bool,
}

pub async fn run(directory: &Path, secret: String, warm_up: u64, seconds: u64) -> Result<Value> {
    ensure!(
        directory.join("veyvox.db").exists(),
        "prepare the directory first"
    );
    let app = super::open(directory, secret).await?;
    let (people, channels, messages) = app
        .store
        .read(|connection| {
            let ids = |query: &str| -> Result<Vec<i64>, StoreError> {
                let mut query = connection.prepare(query)?;
                let ids = query.query_map([], |row| row.get(0))?;
                Ok(ids.collect::<Result<_, _>>()?)
            };
            Ok::<_, StoreError>((
                ids("SELECT id FROM users")?,
                ids("SELECT id FROM channels WHERE type = 'text' AND name LIKE 'text-%'")?,
                count(connection)?,
            ))
        })
        .await?;
    ensure!(!channels.is_empty(), "it was not made for a benchmark");

    let lab = Arc::new(Lab {
        app,
        directory: directory.to_owned(),
        people: people
            .into_iter()
            .map(|id| UserId::new(id.cast_unsigned()))
            .collect(),
        channels: channels
            .into_iter()
            .map(|id| ConversationId::new(id.cast_unsigned()))
            .collect(),
        expected: AtomicUsize::new(messages),
        seed: AtomicU32::new(1),
        warm_up: Duration::from_secs(warm_up),
        duration: Duration::from_secs(seconds),
    });
    let load = |writers, readers, has_backup| Load {
        writers,
        readers,
        has_backup,
    };
    let mut scenarios = serde_json::Map::new();
    for (name, load) in [
        ("write_alone", load(1, 0, false)),
        ("write_together", load(AT_ONCE, 0, false)),
        ("read_alone", load(0, 1, false)),
        ("read_together", load(0, AT_ONCE, false)),
        ("mixed", load(AT_ONCE, AT_ONCE, false)),
        ("mixed_during_backup", load(AT_ONCE, AT_ONCE, true)),
    ] {
        scenarios.insert(name.to_owned(), measure(&lab, load).await?);
    }

    let checks = json!({
        "bad_change_harms_no_other": bad_change_harms_no_other(&lab).await?,
        "backup_can_be_restored": backup_can_be_restored(&lab).await?,
        "messages": count_is_right(&lab).await?,
    });
    Ok(json!({
        "messagesBefore": messages,
        "scenarios": scenarios,
        "checks": checks,
        "files": {
            "databaseBytes": size(&directory.join("veyvox.db")),
            "logBytes": size(&directory.join("veyvox.db-wal")),
        },
    }))
}

#[derive(Default)]
struct Measured {
    waiting: Samples,
    changing: Samples,
    storing: Samples,
    writing: Samples,
    reading: Samples,
}

impl Measured {
    fn extend(&mut self, other: Self) {
        self.waiting.extend(other.waiting);
        self.changing.extend(other.changing);
        self.storing.extend(other.storing);
        self.writing.extend(other.writing);
        self.reading.extend(other.reading);
    }
}

async fn measure(lab: &Arc<Lab>, load: Load) -> Result<Value> {
    let begin = Instant::now() + lab.warm_up;
    let end = begin + lab.duration;
    let mut people = JoinSet::new();
    for _ in 0..load.writers {
        people.spawn(write(Arc::clone(lab), begin, end));
    }
    for _ in 0..load.readers {
        people.spawn(read(Arc::clone(lab), begin, end));
    }

    sleep(begin - Instant::now()).await;
    let before = lab.app.store.stats();
    let started = Instant::now();
    let backup = if load.has_backup {
        Some(back_up(lab).await?)
    } else {
        None
    };
    sleep(end.saturating_duration_since(Instant::now())).await;
    let seconds = started.elapsed().as_secs_f64();
    let after = lab.app.store.stats();
    let log = size(&lab.directory.join("veyvox.db-wal"));

    let mut all = Measured::default();
    while let Some(measured) = people.join_next().await {
        all.extend(measured??);
    }

    let changes = after.changes - before.changes;
    let transactions = after.transactions - before.transactions;
    Ok(json!({
        "seconds": seconds,
        "writers": load.writers,
        "readers": load.readers,
        "writesPerSecond": rate(changes, seconds),
        "readsPerSecond": rate(after.reads - before.reads, seconds),
        "changesPerTransaction": rate(changes, as_float(transactions)),
        "writeMs": all.writing.summary(),
        "waitForWriterMs": all.waiting.summary(),
        "changeMs": all.changing.summary(),
        "storeMs": all.storing.summary(),
        "readMs": all.reading.summary(),
        "logBytes": log,
        "backup": backup,
    }))
}

/// Writes one message after the other, as somebody does who waits for each.
async fn write(lab: Arc<Lab>, begin: Instant, end: Instant) -> Result<Measured> {
    let mut numbers = lab.numbers();
    let mut measured = Measured::default();
    while Instant::now() < end {
        let message = lab.message(&mut numbers);
        let asked = Instant::now();
        let (turn, made) = lab
            .app
            .store
            .write(move |write| {
                let turn = Instant::now();
                message.insert(write)?;
                Ok::<_, StoreError>((turn, Instant::now()))
            })
            .await?;
        let stored = Instant::now();
        lab.expected.fetch_add(1, Ordering::Relaxed);

        if asked >= begin {
            measured.waiting.add(turn - asked);
            measured.changing.add(made - turn);
            measured.storing.add(stored - made);
            measured.writing.add(stored - asked);
        }
    }
    Ok(measured)
}

/// Scrolls up in channels, a few pages in each.
async fn read(lab: Arc<Lab>, begin: Instant, end: Instant) -> Result<Measured> {
    const PAGES: usize = 5;

    let mut numbers = lab.numbers();
    let mut measured = Measured::default();
    while Instant::now() < end {
        let channel = lab.channels[numbers.below(lab.channels.len())];
        let mut before: Option<String> = None;
        for _ in 0..PAGES {
            let page = Page::parse(before.as_deref(), None, None)?;
            let asked = Instant::now();
            let rows = lab
                .app
                .store
                .read(move |connection| page.load(connection, channel))
                .await?;
            if asked >= begin {
                measured.reading.add(asked.elapsed());
            }
            let Some(oldest) = rows.first() else {
                break;
            };
            before = Some(oldest.id.to_string());
        }
    }
    Ok(measured)
}

async fn back_up(lab: &Lab) -> Result<Value> {
    let copy = lab.directory.join("measured-backup.db");
    let started = Instant::now();
    lab.app.store.snapshot(copy.clone()).await?;
    let took = started.elapsed();
    let bytes = size(&copy);
    fs::remove_file(copy)?;
    Ok(json!({ "ms": milliseconds(took), "bytes": bytes }))
}

/// Sends many changes at once, one of which cannot be made.
async fn bad_change_harms_no_other(lab: &Arc<Lab>) -> Result<bool> {
    let mut numbers = lab.numbers();
    let mut changes = JoinSet::new();
    for index in 0..WITH_A_BAD_ONE {
        let mut message = lab.message(&mut numbers);
        let is_bad = index == WITH_A_BAD_ONE / 2;
        if is_bad {
            message.channel = ConversationId::new(1);
        }
        let lab = Arc::clone(lab);
        changes.spawn(async move {
            let stored = lab
                .app
                .store
                .write(move |write| message.insert(write))
                .await;
            (is_bad, stored.is_ok())
        });
    }

    let mut is_right = true;
    while let Some(change) = changes.join_next().await {
        let (is_bad, is_stored) = change?;
        is_right &= is_bad != is_stored;
        lab.expected
            .fetch_add(usize::from(is_stored), Ordering::Relaxed);
    }
    Ok(is_right)
}

/// Opens a copy somewhere else, as an instance that lost its database would.
async fn backup_can_be_restored(lab: &Lab) -> Result<bool> {
    let elsewhere = lab.directory.join("restored");
    fs::create_dir(&elsewhere)?;
    let copy = elsewhere.join("veyvox.db");
    lab.app.store.snapshot(copy.clone()).await?;

    let restored = Store::open(&copy, &Options::default())?;
    let (messages, verdict) = restored
        .read(|connection| {
            let verdict: String =
                connection.query_row("PRAGMA integrity_check", [], |row| row.get(0))?;
            Ok::<_, StoreError>((count(connection)?, verdict))
        })
        .await?;
    drop(restored);
    Ok(verdict == "ok" && messages == lab.expected.load(Ordering::Relaxed))
}

async fn count_is_right(lab: &Lab) -> Result<Value> {
    let stored = lab.app.store.read(count).await?;
    let expected = lab.expected.load(Ordering::Relaxed);
    Ok(json!({ "expected": expected, "stored": stored, "isRight": expected == stored }))
}

impl Lab {
    fn numbers(&self) -> Numbers {
        Numbers(self.seed.fetch_add(1, Ordering::Relaxed))
    }

    fn message(&self, numbers: &mut Numbers) -> Row {
        Row {
            id: self.app.ids.next(MessageId::new),
            channel: self.channels[numbers.below(self.channels.len())],
            author: self.people[numbers.below(self.people.len())],
            content: text(numbers),
            created_at: clock::now(),
        }
    }
}

fn count(connection: &veyvox_store::rusqlite::Connection) -> Result<usize, StoreError> {
    let count: i64 = connection.query_row("SELECT count(*) FROM messages", [], |row| row.get(0))?;
    Ok(usize::try_from(count).unwrap_or_default())
}

fn size(path: &Path) -> u64 {
    path.metadata().map_or(0, |metadata| metadata.len())
}

/// How many for each, with one decimal, and 0 without any.
fn rate(count: u64, by: f64) -> f64 {
    if by > 0.0 {
        (as_float(count) / by * 10.0).round() / 10.0
    } else {
        0.0
    }
}

#[expect(
    clippy::cast_precision_loss,
    reason = "nothing here is counted up to 2^53"
)]
const fn as_float(count: u64) -> f64 {
    count as f64
}
