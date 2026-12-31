//! What goes wrong here, for whoever runs the server. See `docs/systems/diagnostics.md`.
//!
//! A report has fixed words and numbers, never what somebody wrote or who they are.
//! Reporting is best effort: nobody waits for it, and nobody hears if it fails.

use std::{
    collections::VecDeque,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::Duration,
};

use reqwest::{Method, StatusCode};
use serde::Serialize;
use veyvox_protocol::ErrorCode;

use tokio::sync::Notify;

use crate::{Origin, tasks, time::sleep};

/// What goes wrong at once usually has one reason.
const GATHER: Duration = Duration::from_secs(5);
const TRY_AGAIN: Duration = Duration::from_mins(1);
const PATIENCE: Duration = Duration::from_secs(5);
const MAX_WAITING: usize = 100;
/// The server takes no more in one report.
const MAX_AT_ONCE: usize = 10;
const MAX_TRIES: u32 = 3;
/// Longer ones are no paths of the server.
const MAX_ROUTE: usize = 300;

/// Under what name a client keeps the [`crash_place`] where it failed, as JSON, until it runs again.
pub const CRASHED_AT: &str = "crashed-at";

/// Errors that this program wrote into its log and that nobody told yet.
static LOGGED: Mutex<VecDeque<String>> = Mutex::new(VecDeque::new());
static HAS_LOGGED: Notify = Notify::const_new();

const CLIENT: &str = if cfg!(target_arch = "wasm32") {
    "web"
} else if cfg!(target_os = "android") {
    "android"
} else {
    "desktop"
};

/// What this runs on, for example `windows-x86_64`. A page does not say.
fn system() -> Option<String> {
    use std::env::consts::{ARCH, OS};
    (!cfg!(target_arch = "wasm32")).then(|| format!("{OS}-{ARCH}"))
}

/// Something that went wrong.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Trouble {
    /// The server did not answer, or said no.
    Request {
        /// What was to be done.
        method: Method,
        /// Where. What is asked for behind it is left out.
        path: String,
        /// The status, if there was an answer.
        status: Option<u16>,
        /// The code of the refusal.
        code: Option<ErrorCode>,
    },
    /// The connection is gone, and comes back by itself.
    Offline,
    /// The server refused something that came over the connection.
    Refused(ErrorCode),
    /// The server says something that this client cannot read.
    Incompatible,
    /// A call lost its connection, and looks for another way.
    CallReconnecting,
    /// A call ended because its connection could not be had.
    CallFailed,
    /// The client itself failed, at this place of its source code: `app.rs:12:3`.
    Crash(String),
    /// The client wrote an error into its log, at this place of its source code.
    Logged(String),
}

/// One report, as it is sent.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
struct Report {
    event: &'static str,
    subsystem: &'static str,
    level: &'static str,
    version: &'static str,
    client: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    system: Option<String>,
    count: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    method: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    route: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    status: Option<u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error_code: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    state: Option<&'static str>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    frames: Vec<String>,
}

impl Report {
    fn of(trouble: Trouble) -> Self {
        let (event, subsystem, level) = trouble.kind();
        let report = Self {
            event,
            subsystem,
            level,
            version: env!("CARGO_PKG_VERSION"),
            client: CLIENT,
            system: system(),
            count: 1,
            ..Self::default()
        };
        match trouble {
            Trouble::Request {
                method,
                path,
                status,
                code,
            } => Self {
                method: Some(method.to_string()),
                route: route(&path),
                status,
                error_code: code.map(ErrorCode::as_str),
                ..report
            },
            Trouble::Refused(code) => Self {
                error_code: Some(code.as_str()),
                ..report
            },
            Trouble::Offline => Self {
                state: Some("disconnected"),
                ..report
            },
            Trouble::Incompatible => Self {
                state: Some("failed"),
                ..report
            },
            Trouble::CallReconnecting => Self {
                state: Some("reconnecting"),
                ..report
            },
            Trouble::CallFailed => report,
            Trouble::Crash(place) | Trouble::Logged(place) => Self {
                frames: vec![place],
                ..report
            },
        }
    }

    /// Whether this is the same trouble once more.
    fn is_like(&self, other: &Self) -> bool {
        let count = other.count;
        *other
            == Self {
                count,
                ..self.clone()
            }
    }
}

impl Trouble {
    /// What the server calls it: the event, the part of the client, and how bad it is.
    const fn kind(&self) -> (&'static str, &'static str, &'static str) {
        match self {
            Self::Request {
                status: Some(..500),
                ..
            } => ("api-failed", "api", "warning"),
            Self::Request { .. } => ("api-failed", "api", "error"),
            Self::Offline => ("ws-closed", "websocket", "warning"),
            Self::Refused(_) | Self::Incompatible => ("ws-error", "websocket", "error"),
            Self::CallReconnecting => ("voice-state", "voice", "warning"),
            Self::CallFailed => ("voice-connect-failed", "voice", "error"),
            Self::Crash(_) => ("runtime-error", "app", "error"),
            Self::Logged(_) => ("console-error", "app", "error"),
        }
    }
}

/// A place in the source code as [`Trouble::Crash`] says it. The folders are left out: they are
/// those of whoever built it.
#[must_use]
pub fn crash_place(file: &str, line: u32, column: u32) -> String {
    let name = file.rsplit(['/', '\\']).next().unwrap_or_default();
    format!("{name}:{line}:{column}")
}

/// Keeps an error that was written into the log, until [`next_logged`] hears of it. Only the
/// place: what it says may be about somebody. Never waits, so any thread can call it.
pub fn logged(file: &str, line: u32) {
    let name = file.rsplit(['/', '\\']).next().unwrap_or_default();
    let place = format!("{name}:{line}");
    let mut logged = LOGGED.lock().unwrap_or_else(PoisonError::into_inner);
    if logged.len() < MAX_WAITING {
        logged.push_back(place);
    }
    drop(logged);
    HAS_LOGGED.notify_one();
}

/// Waits for the next error in the log.
pub async fn next_logged() -> Trouble {
    loop {
        let next = LOGGED
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .pop_front();
        if let Some(place) = next {
            return Trouble::Logged(place);
        }
        HAS_LOGGED.notified().await;
    }
}

/// A path without ids and without what is asked for, which can be the words of a search. The
/// server takes out whatever else is not the same for everybody.
fn route(path: &str) -> Option<String> {
    let path = path.split(['?', '#']).next().unwrap_or_default();
    let is_id = |part: &str| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit());
    let parts = path
        .split('/')
        .map(|part| if is_id(part) { ":id" } else { part });
    (path.len() <= MAX_ROUTE).then(|| format!("/api{}", parts.collect::<Vec<_>>().join("/")))
}

#[derive(Debug)]
struct Waiting {
    report: Report,
    tries: u32,
}

#[derive(Debug, Default)]
struct Queue {
    waiting: VecDeque<Waiting>,
    /// Whether somebody is going to send what waits.
    is_sending: bool,
    /// The server takes no reports.
    is_unwanted: bool,
    /// Somebody chose that nothing is told.
    is_silent: bool,
}

impl Queue {
    /// Keeps it. Whether somebody has to begin sending.
    fn add(&mut self, report: Report) -> bool {
        if self.is_unwanted || self.is_silent {
            return false;
        }
        let same = self
            .waiting
            .iter_mut()
            .find(|it| it.report.is_like(&report));
        if let Some(same) = same {
            same.report.count = same.report.count.saturating_add(1);
        } else if self.waiting.len() < MAX_WAITING {
            self.waiting.push_back(Waiting { report, tries: 0 });
        }
        !std::mem::replace(&mut self.is_sending, true)
    }

    /// What goes next. Nothing if nobody has to send any more.
    fn take(&mut self) -> Vec<Waiting> {
        let count = self.waiting.len().min(MAX_AT_ONCE);
        self.is_sending = count > 0;
        self.waiting.drain(..count).collect()
    }

    /// What the server did with it, and how long to leave it alone.
    fn sent(&mut self, reports: Vec<Waiting>, status: Option<StatusCode>) -> Duration {
        match status {
            Some(StatusCode::NOT_FOUND | StatusCode::GONE) => {
                self.is_unwanted = true;
                self.waiting.clear();
                Duration::ZERO
            }
            Some(StatusCode::BAD_REQUEST | StatusCode::PAYLOAD_TOO_LARGE) => GATHER,
            Some(status) if status.is_success() => GATHER,
            // Chosen while it was on its way.
            _ if self.is_silent => GATHER,
            _ => {
                for it in reports.into_iter().rev() {
                    let tries = it.tries + 1;
                    if tries < MAX_TRIES {
                        self.waiting.push_front(Waiting { tries, ..it });
                    }
                }
                TRY_AGAIN
            }
        }
    }
}

/// Where trouble is told. Whoever has a copy tells the same server.
#[derive(Debug, Clone)]
pub struct Reports {
    http: reqwest::Client,
    origin: Origin,
    queue: Arc<Mutex<Queue>>,
}

impl Reports {
    pub(crate) fn new(http: reqwest::Client, origin: Origin) -> Self {
        Self {
            http,
            origin,
            queue: Arc::default(),
        }
    }

    /// Whether anything is told, as somebody chose. What still waits is forgotten if not.
    pub fn choose(&self, is_wanted: bool) {
        let mut queue = self.queue();
        queue.is_silent = !is_wanted;
        if !is_wanted {
            queue.waiting.clear();
        }
    }

    /// Tells it to whoever runs the server, some time soon.
    pub fn tell(&self, trouble: Trouble) {
        if self.queue().add(Report::of(trouble)) {
            tasks::begin(self.clone().send());
        }
    }

    async fn send(self) {
        let mut wait = GATHER;
        loop {
            sleep(wait).await;
            let reports = self.queue().take();
            if reports.is_empty() {
                return;
            }
            let events: Vec<_> = reports.iter().map(|it| &it.report).collect();
            let answer = self
                .http
                .post(self.origin.at("/api/diagnostics"))
                .timeout(PATIENCE)
                .json(&serde_json::json!({ "events": events }))
                .send()
                .await;
            let status = answer.ok().map(|answer| answer.status());
            wait = self.queue().sent(reports, status);
        }
    }

    fn queue(&self) -> MutexGuard<'_, Queue> {
        self.queue.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[cfg(test)]
mod tests {
    use rstest::rstest;
    use serde_json::json;

    use super::*;

    fn refused(path: &str) -> Report {
        Report::of(Trouble::Request {
            method: Method::GET,
            path: path.to_owned(),
            status: Some(404),
            code: Some(ErrorCode::NotFound),
        })
    }

    #[test]
    fn a_request_that_failed_is_told_without_what_was_searched() {
        assert_eq!(
            serde_json::to_value(refused("/channels/1/search?q=secret")).unwrap(),
            json!({
                "event": "api-failed", "subsystem": "api", "level": "warning",
                "version": env!("CARGO_PKG_VERSION"), "client": "desktop", "count": 1,
                "system": system(),
                "method": "GET", "route": "/api/channels/:id/search", "status": 404,
                "errorCode": "not_found",
            })
        );
    }

    #[rstest]
    #[case(Some(429), "warning")]
    #[case(Some(502), "error")]
    #[case(None, "error")]
    fn no_answer_is_worse_than_a_no(#[case] status: Option<u16>, #[case] level: &str) {
        let report = Report::of(Trouble::Request {
            method: Method::POST,
            path: "/spaces".to_owned(),
            status,
            code: None,
        });

        assert_eq!(report.level, level);
    }

    #[test]
    fn a_place_does_not_say_who_built_it() {
        assert_eq!(crash_place("/builds/veyvox/src/app.rs", 1, 2), "app.rs:1:2");
        assert_eq!(crash_place(r"D:\builds\src\app.rs", 1, 2), "app.rs:1:2");
    }

    #[test]
    fn the_same_trouble_is_counted() {
        let mut queue = Queue::default();

        assert!(queue.add(refused("/spaces")));
        assert!(!queue.add(refused("/spaces")));
        assert!(!queue.add(refused("/social/friends")));

        let counts: Vec<_> = queue.take().iter().map(|it| it.report.count).collect();
        assert_eq!(counts, [2, 1]);
    }

    #[test]
    fn only_so_many_wait_and_go_at_once() {
        let mut queue = Queue::default();
        for number in 0..=MAX_WAITING {
            queue.add(refused(&format!("/part-{number}")));
        }

        assert_eq!(queue.waiting.len(), MAX_WAITING);
        assert_eq!(queue.take().len(), MAX_AT_ONCE);
    }

    #[test]
    fn it_begins_again_after_everything_was_sent() {
        let mut queue = Queue::default();
        queue.add(refused("/spaces"));
        let reports = queue.take();
        assert_eq!(queue.sent(reports, Some(StatusCode::NO_CONTENT)), GATHER);
        assert!(queue.take().is_empty());

        assert!(queue.add(refused("/spaces")));
    }

    #[test]
    fn what_did_not_arrive_is_tried_three_times() {
        let mut queue = Queue::default();
        queue.add(refused("/spaces"));

        for _ in 0..3 {
            let reports = queue.take();
            assert_eq!(reports.len(), 1);
            assert_eq!(queue.sent(reports, None), TRY_AGAIN);
        }

        assert!(queue.take().is_empty());
    }

    #[test]
    fn nothing_is_told_or_kept_once_somebody_chose_so() {
        let mut queue = Queue::default();
        queue.add(refused("/spaces"));
        let on_the_way = queue.take();

        queue.is_silent = true;

        assert!(!queue.add(refused("/spaces")));
        queue.sent(on_the_way, None);
        assert!(queue.take().is_empty());
    }

    #[tokio::test]
    async fn an_error_in_the_log_is_told_by_its_place_only() {
        logged("/builds/veyvox/src/app.rs", 12);

        let trouble = next_logged().await;

        assert_eq!(trouble, Trouble::Logged("app.rs:12".to_owned()));
        assert_eq!(Report::of(trouble).event, "console-error");
    }

    #[test]
    fn a_server_without_reports_is_left_alone() {
        let mut queue = Queue::default();
        queue.add(refused("/spaces"));
        let reports = queue.take();

        queue.sent(reports, Some(StatusCode::NOT_FOUND));

        assert!(!queue.add(refused("/spaces")));
        assert!(queue.take().is_empty());
    }
}
