//! A file on a server, read while it arrives.
//!
//! One answer of the server is read for as long as it goes on from where the reader is. If
//! the reader goes far away, that place is asked for. Not much more is taken than is needed
//! soon: most films are never seen to the end.

use std::{
    io,
    sync::Arc,
    time::{Duration, Instant},
};

use anyhow::{Context as _, Result, bail, ensure};
use parking_lot::{Condvar, Mutex};
use reqwest::{
    Client, Response, StatusCode,
    header::{ACCEPT_ENCODING, CONTENT_RANGE, HeaderMap, RANGE},
};
use tokio::{runtime::Handle, sync::Notify, task::AbortHandle, time::timeout};
use veyvox_video::FileSource;

use super::store::{MOST, Store};

/// How much is taken ahead of the reader before somebody plays it, and after.
const AHEAD_OF_A_GLANCE: u64 = 1024 * 1024;
const AHEAD: u64 = 8 * 1024 * 1024;
/// Reading over so much is quicker than to ask again.
const SKIPPED: u64 = 1024 * 1024;
/// A server that says nothing for so long is gone.
const PATIENCE: Duration = Duration::from_secs(20);
/// How often it is asked again, and how long after the first time. Doubles each time.
const ATTEMPTS: u32 = 5;
const FIRST_WAIT: Duration = Duration::from_millis(300);
/// How long to wait before more is read ahead, when there was enough. Without it a server
/// would be asked for every little piece.
const REST: u64 = 2 * 1024 * 1024;

#[derive(Debug, Default)]
struct State {
    store: Store,
    /// Where the next byte is read from.
    reader: u64,
    length: Option<u64>,
    /// Whether a file can be asked for from any place. Unknown before the first answer.
    can_jump: Option<bool>,
    is_played: bool,
    has_failed: bool,
    is_over: bool,
}

#[derive(Default)]
struct Shared {
    state: Mutex<State>,
    arrived: Condvar,
    is_read: Notify,
}

/// A file that arrives. It stops when this is dropped, and whoever reads it is told.
pub(super) struct Download {
    shared: Arc<Shared>,
    task: AbortHandle,
}

impl Download {
    /// Asks for a file. It needs a tokio runtime.
    pub(super) fn start(runtime: &Handle, client: Client, address: String) -> Self {
        let shared = Arc::new(Shared::default());
        let own = Arc::clone(&shared);
        let task = runtime.spawn(async move {
            if let Err(problem) = arrive(&own, &client, &address).await {
                // Not where from: that is nobody's business.
                tracing::info!(%problem, "a file does not arrive");
                own.state.lock().has_failed = true;
                own.arrived.notify_all();
            }
        });
        Self {
            shared,
            task: task.abort_handle(),
        }
    }

    pub(super) fn reader(&self) -> Reader {
        Reader(Arc::clone(&self.shared))
    }

    /// Somebody plays it, so more is taken ahead.
    pub(super) fn play(&self) {
        self.shared.state.lock().is_played = true;
        self.shared.is_read.notify_one();
    }

    /// Whether there will never be more of it.
    pub(super) fn has_failed(&self) -> bool {
        self.shared.state.lock().has_failed
    }

    /// Which share of the file is there, from its beginning up to where the reader is and
    /// what follows that.
    pub(super) fn share(&self) -> Option<f64> {
        let state = self.shared.state.lock();
        let length = state.length.filter(|length| *length > 0)?;
        let there = state.store.missing_from(state.reader).max(state.reader);
        #[expect(clippy::cast_precision_loss, reason = "it is a share")]
        let share = there as f64 / length as f64;
        Some(share.min(1.0))
    }
}

impl Drop for Download {
    fn drop(&mut self) {
        self.task.abort();
        self.shared.state.lock().is_over = true;
        self.shared.arrived.notify_all();
    }
}

/// Reads the file on a thread that may wait.
pub(super) struct Reader(Arc<Shared>);

impl FileSource for Reader {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let mut state = self.0.state.lock();
        loop {
            if state.is_over || buffer.is_empty() {
                return Err(io::ErrorKind::BrokenPipe.into());
            }
            let count = state.store.read(state.reader, buffer);
            if count > 0 {
                state.reader += count as u64;
                drop(state);
                self.0.is_read.notify_one();
                return Ok(count);
            }
            if state.length.is_some_and(|length| state.reader >= length) {
                return Ok(0);
            }
            if state.has_failed {
                return Err(io::ErrorKind::ConnectionAborted.into());
            }
            self.0.is_read.notify_one();
            self.0.arrived.wait(&mut state);
        }
    }

    fn length(&self) -> Option<u64> {
        let mut state = self.0.state.lock();
        while state.can_jump.is_none() && !state.has_failed && !state.is_over {
            self.0.arrived.wait(&mut state);
        }
        // What is kept as a whole needs no server to go back.
        let is_small = state.length.is_some_and(|length| length <= MOST);
        state
            .length
            .filter(|_| is_small || state.can_jump == Some(true))
    }

    fn seek(&mut self, place: u64) {
        self.0.state.lock().reader = place;
        self.0.is_read.notify_one();
    }
}

/// What to do for the reader.
#[derive(Debug, PartialEq, Eq)]
enum Need {
    /// Go on from here.
    More(u64),
    /// Everything the reader needs soon is there.
    Nothing,
}

impl State {
    fn need(&self) -> Need {
        let missing = self.store.missing_from(self.reader);
        let ahead = if self.is_played {
            AHEAD
        } else {
            AHEAD_OF_A_GLANCE
        };
        let is_all = self.length.is_some_and(|length| missing >= length);
        if is_all || missing >= self.reader + ahead {
            Need::Nothing
        } else {
            Need::More(missing)
        }
    }
}

/// Brings the file for as long as somebody reads it.
async fn arrive(shared: &Shared, client: &Client, address: &str) -> Result<()> {
    let mut failures = 0;
    loop {
        let need = shared.state.lock().need();
        let Need::More(start) = need else {
            shared.is_read.notified().await;
            continue;
        };
        let before = Instant::now();
        match ask(shared, client, address, start).await {
            Ok(mut answer) => match take(shared, &mut answer, start).await {
                Ok(()) => failures = 0,
                Err(problem) => {
                    tracing::debug!(%problem, "an answer broke off");
                    // One that brought something for a while is no failure.
                    failures = if before.elapsed() > PATIENCE {
                        1
                    } else {
                        failures + 1
                    };
                }
            },
            Err(Refused::Now(problem)) => {
                tracing::debug!(%problem, "no answer");
                failures += 1;
            }
            Err(Refused::Forever(problem)) => return Err(problem),
        }
        if failures > ATTEMPTS {
            bail!("the server does not answer");
        }
        if failures > 0 {
            tokio::time::sleep(FIRST_WAIT * 2_u32.pow(failures - 1)).await;
        }
    }
}

enum Refused {
    /// It can be another time.
    Now(anyhow::Error),
    Forever(anyhow::Error),
}

/// Asks for a file from a place on, and learns how long it is.
async fn ask(
    shared: &Shared,
    client: &Client,
    address: &str,
    start: u64,
) -> Result<Response, Refused> {
    let request = client
        .get(address)
        .header(RANGE, format!("bytes={start}-"))
        // Its bytes are counted, so they have to come as they are.
        .header(ACCEPT_ENCODING, "identity");
    let answer = timeout(PATIENCE, request.send())
        .await
        .map_err(|late| Refused::Now(late.into()))?
        .map_err(|error| Refused::Now(error.without_url().into()))?;
    let status = answer.status();
    if status.is_server_error() || status == StatusCode::TOO_MANY_REQUESTS {
        return Err(Refused::Now(anyhow::anyhow!("the server says {status}")));
    }
    learn(shared, start, &answer).map_err(Refused::Forever)?;
    Ok(answer)
}

fn learn(shared: &Shared, start: u64, answer: &Response) -> Result<()> {
    let status = answer.status();
    let (length, can_jump) = match status {
        StatusCode::PARTIAL_CONTENT => {
            let (first, length) = range(answer.headers()).context("a range without a place")?;
            ensure!(first == start, "it is another part of the file");
            (length, true)
        }
        StatusCode::OK => (answer.content_length(), false),
        StatusCode::RANGE_NOT_SATISFIABLE if start > 0 => (Some(start), true),
        _ => bail!("the server says {status}"),
    };

    let mut state = shared.state.lock();
    ensure!(
        state.length.is_none() || length.is_none() || state.length == length,
        "it is another file now"
    );
    state.length = state.length.or(length);
    state.can_jump = Some(can_jump);
    drop(state);
    shared.arrived.notify_all();
    Ok(())
}

/// Where a part begins, and how long all of it is.
fn range(headers: &HeaderMap) -> Option<(u64, Option<u64>)> {
    let range = headers.get(CONTENT_RANGE)?.to_str().ok()?;
    let (part, length) = range.strip_prefix("bytes ")?.split_once('/')?;
    let (first, _) = part.split_once('-')?;
    Some((first.trim().parse().ok()?, length.trim().parse().ok()))
}

/// Takes what an answer brings, until another place is needed or it ends.
async fn take(shared: &Shared, answer: &mut Response, start: u64) -> Result<()> {
    let is_whole = answer.status() == StatusCode::OK;
    let mut place = if is_whole { 0 } else { start };
    loop {
        let bytes = timeout(PATIENCE, answer.chunk()).await?;
        let Some(bytes) = bytes.map_err(reqwest::Error::without_url)? else {
            let mut state = shared.state.lock();
            if state.length.is_none() {
                state.length = Some(place);
            }
            let is_cut = state.length != Some(place);
            drop(state);
            shared.arrived.notify_all();
            ensure!(!is_cut, "it ended too early");
            return Ok(());
        };

        {
            let mut state = shared.state.lock();
            state.store.write(place, &bytes);
            let reader = state.reader;
            state.store.tidy(reader);
        }
        place += bytes.len() as u64;
        shared.arrived.notify_all();

        // Whoever cannot ask for a place has to take everything up to it.
        loop {
            let need = shared.state.lock().need();
            match need {
                Need::Nothing => rest(shared, place).await,
                Need::More(_) if is_whole => break,
                Need::More(missing) if (place..=place + SKIPPED).contains(&missing) => break,
                // Somewhere else, or this answer brings again what is there.
                Need::More(_) => return Ok(()),
            }
        }
    }
}

/// Waits until the reader has come nearer, or goes elsewhere.
async fn rest(shared: &Shared, place: u64) {
    loop {
        shared.is_read.notified().await;
        let state = shared.state.lock();
        if state.reader > place || state.reader + AHEAD.saturating_sub(REST) >= place {
            return;
        }
        if state.need() != Need::Nothing {
            return;
        }
    }
}
