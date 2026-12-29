//! The connection to the server: when to connect, what to say first, when to give up on
//! a silent one, and how to go on after a break without missing anything.
//!
//! [`Connection`] only decides. It opens no socket and reads no clock: whoever drives it
//! tells it what happened and when, and does what it asks for. So the same rules hold on
//! computers, phones and in browsers. See `docs/systems/websocket.md`.

use std::{collections::VecDeque, time::Duration};

use serde::Deserialize;
use veyvox_protocol::{ClientEvent, ServerEvent};

use crate::Token;

/// How often the server is asked whether it is still there.
const HEARTBEAT: Duration = Duration::from_secs(15);
/// After this many questions without any answer the connection is dead. A socket whose
/// network is gone stays open for minutes.
const SILENT_BEATS: u32 = 3;
/// How long an answer may take right after the network changed.
const PROBE: Duration = Duration::from_secs(5);
/// Whoever was heard this recently needs no question.
const RECENTLY: Duration = Duration::from_secs(20);
const FIRST_RETRY: Duration = Duration::from_secs(1);
const LAST_RETRY: Duration = Duration::from_secs(30);

/// What the one who drives a [`Connection`] has to do, in this order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    /// Open a socket, and close the one from before if there still is one. Its end is
    /// not to be waited for or told.
    Open,
    /// Send this over the socket.
    Send(String),
    /// Close the socket without telling.
    Close,
}

/// Something for the client.
#[derive(Debug, Clone)]
pub enum Notice {
    /// Something the server said.
    Event(Box<ServerEvent>),
    /// The server did not let the token in. The connection keeps trying; a request
    /// finds out whether the token is worth nothing any more.
    Refused,
    /// There is a session now, or none for the moment.
    Online(bool),
    /// The server starts the session with something this client cannot read: one of the
    /// two is too old for the other.
    Incompatible,
}

/// The rules of one signed-in account's connection.
///
/// Times are durations since any moment that stays the same.
#[derive(Debug)]
pub struct Connection {
    token: Token,
    /// From 0 to 1, so that not everybody is back at once after a restart.
    random: fn() -> f64,
    link: Link,
    /// What resumes the session, once the server gave it.
    session: Option<String>,
    /// How many events of the session arrived.
    seen: u64,
    attempts: u32,
    actions: VecDeque<Action>,
    notices: VecDeque<Notice>,
}

#[derive(Debug, Clone, Copy)]
enum Link {
    /// Waiting to try again.
    Down {
        retry_at: Duration,
    },
    Opening {
        since: Duration,
    },
    Open(Open),
    Stopped,
}

/// A socket that is open.
#[derive(Debug, Clone, Copy)]
struct Open {
    /// Whether the server let it into a session.
    is_live: bool,
    heard_at: Duration,
    beat_at: Duration,
    silent_beats: u32,
    /// When it is dead unless something is heard before.
    probe_ends: Option<Duration>,
}

/// As much of an event as is needed to count it.
#[derive(Deserialize)]
struct Kind {
    #[serde(rename = "type")]
    name: String,
}

impl Connection {
    /// A connection for whoever has this token. It wants to open at once.
    #[must_use]
    pub fn new(token: Token, now: Duration, random: fn() -> f64) -> Self {
        Self {
            token,
            random,
            link: Link::Opening { since: now },
            session: None,
            seen: 0,
            attempts: 0,
            actions: VecDeque::from([Action::Open]),
            notices: VecDeque::new(),
        }
    }

    /// What has to be done next.
    pub fn next_action(&mut self) -> Option<Action> {
        self.actions.pop_front()
    }

    /// What the client has to know next.
    pub fn next_notice(&mut self) -> Option<Notice> {
        self.notices.pop_front()
    }

    /// When [`Self::wake`] has to be called, if nothing happens before.
    #[must_use]
    pub fn deadline(&self) -> Option<Duration> {
        match self.link {
            Link::Down { retry_at } => Some(retry_at),
            Link::Open(open) => Some(
                open.probe_ends
                    .map_or(open.beat_at, |ends| ends.min(open.beat_at)),
            ),
            Link::Opening { .. } | Link::Stopped => None,
        }
    }

    /// Whether there is a session to send something in.
    #[must_use]
    pub const fn is_online(&self) -> bool {
        matches!(self.link, Link::Open(Open { is_live: true, .. }))
    }

    /// Sends an event. `false` means that it was not handed to an open socket. Of one
    /// that was, nobody knows whether it arrived.
    pub fn send(&mut self, event: &ClientEvent) -> bool {
        if !self.is_online() {
            return false;
        }
        self.write(event);
        true
    }

    /// The socket is open.
    pub fn opened(&mut self, now: Duration) {
        if !matches!(self.link, Link::Opening { .. }) {
            return;
        }
        self.link = Link::Open(Open {
            is_live: false,
            heard_at: now,
            beat_at: now + HEARTBEAT,
            silent_beats: 0,
            probe_ends: None,
        });
        let token = self.token.reveal().to_owned();
        self.write(&match self.session.clone() {
            Some(session) => ClientEvent::Resume {
                token,
                session,
                seen: self.seen,
            },
            None => ClientEvent::Auth {
                token,
                resumable: true,
            },
        });
    }

    /// The socket brought a message.
    pub fn received(&mut self, text: &str, now: Duration) {
        let Link::Open(open) = &mut self.link else {
            return;
        };
        open.heard_at = now;
        open.silent_beats = 0;
        open.probe_ends = None;
        let is_live = open.is_live;

        let kind = serde_json::from_str::<Kind>(text).map(|kind| kind.name);
        let kind = kind.as_deref().unwrap_or_default();
        let is_counted = !matches!(kind, "ready" | "resumed" | "pong");
        // Whatever comes of it: the server counts what it sent.
        self.seen += u64::from(is_live && is_counted);
        match kind {
            "pong" => return,
            "error" if !is_live => self.notices.push_back(Notice::Refused),
            _ => {}
        }

        let event = match serde_json::from_str::<ServerEvent>(text) {
            Ok(event) => event,
            Err(error) if kind == "ready" => {
                tracing::error!(%error, "the start of the session cannot be read");
                self.notices.push_back(Notice::Incompatible);
                return;
            }
            Err(error) => {
                // A newer server may say more than this client knows.
                tracing::debug!(kind, %error, "an event was skipped");
                return;
            }
        };
        match &event {
            ServerEvent::Ready(ready) => {
                self.session.clone_from(&ready.session);
                self.seen = 0;
                self.enter();
            }
            ServerEvent::Resumed => self.enter(),
            _ => {}
        }
        self.notices.push_back(Notice::Event(Box::new(event)));
    }

    /// The socket is closed, or could not be opened.
    pub fn closed(&mut self, now: Duration) {
        if !matches!(self.link, Link::Opening { .. } | Link::Open(_)) {
            return;
        }
        self.leave();
        self.link = Link::Down {
            retry_at: now + self.wait(),
        };
        self.attempts = self.attempts.saturating_add(1);
    }

    /// The time of [`Self::deadline`] has come.
    pub fn wake(&mut self, now: Duration) {
        match &mut self.link {
            Link::Down { retry_at } if *retry_at <= now => self.open(now),
            Link::Open(Open {
                probe_ends: Some(ends),
                ..
            }) if *ends <= now => {
                if now.saturating_sub(*ends) > PROBE {
                    // The program was asleep meanwhile, and the answer may wait in line.
                    *ends = now + PROBE;
                    self.ping();
                } else {
                    self.replace(now);
                }
            }
            Link::Open(open) if open.beat_at <= now => {
                // Counted from now: after a sleep of the computer it is one beat, not
                // all that were missed.
                open.beat_at = now + HEARTBEAT;
                open.silent_beats += 1;
                if open.silent_beats > SILENT_BEATS {
                    self.replace(now);
                } else {
                    self.ping();
                }
            }
            Link::Down { .. } | Link::Opening { .. } | Link::Open(_) | Link::Stopped => {}
        }
    }

    /// The network changed, or somebody came back to the app after a while. Connects at
    /// once instead of after the wait, and asks an open connection whether it works.
    pub fn check(&mut self, network_changed: bool, now: Duration) {
        match &mut self.link {
            Link::Stopped => {}
            Link::Open(open) => {
                let is_recent = now.saturating_sub(open.heard_at) < RECENTLY;
                if open.probe_ends.is_none() && (network_changed || !is_recent) {
                    open.probe_ends = Some(now + PROBE);
                    self.ping();
                }
            }
            Link::Opening { since } if !network_changed && now.saturating_sub(*since) < PROBE => {}
            Link::Opening { .. } | Link::Down { .. } => self.replace(now),
        }
    }

    /// Ends the connection for good.
    pub fn stop(&mut self) {
        if matches!(self.link, Link::Stopped) {
            return;
        }
        self.leave();
        self.link = Link::Stopped;
        self.actions.push_back(Action::Close);
    }

    fn enter(&mut self) {
        self.attempts = 0;
        if let Link::Open(open) = &mut self.link {
            open.is_live = true;
        }
        self.notices.push_back(Notice::Online(true));
    }

    /// Whoever has a session loses it for the moment. It can still be resumed.
    fn leave(&mut self) {
        if self.is_online() {
            self.notices.push_back(Notice::Online(false));
        }
    }

    /// Opens another socket now. The end of the old one is not waited for, because on a
    /// dead network that takes as long as what this avoids.
    fn replace(&mut self, now: Duration) {
        self.leave();
        self.attempts = 0;
        self.open(now);
    }

    fn open(&mut self, now: Duration) {
        self.link = Link::Opening { since: now };
        self.actions.push_back(Action::Open);
    }

    fn wait(&self) -> Duration {
        let longest = FIRST_RETRY
            .saturating_mul(1_u32.checked_shl(self.attempts).unwrap_or(u32::MAX))
            .min(LAST_RETRY);
        longest.mul_f64(0.5 + (self.random)().clamp(0.0, 1.0) / 2.0)
    }

    /// Says how far it came, so that the server can forget what it kept until there.
    fn ping(&mut self) {
        let seen = (self.is_online() && self.session.is_some()).then_some(self.seen);
        self.write(&ClientEvent::Ping { seen });
    }

    fn write(&mut self, event: &ClientEvent) {
        match serde_json::to_string(event) {
            Ok(text) => self.actions.push_back(Action::Send(text)),
            Err(error) => tracing::error!(%error, "an event cannot be written"),
        }
    }
}

#[cfg(test)]
mod tests {
    use rstest::rstest;
    use serde_json::{Value, json};

    use super::*;

    const SECOND: Duration = Duration::from_secs(1);

    /// A connection and the server it talks to, with a clock that is set by hand.
    struct Scene {
        connection: Connection,
        now: Duration,
    }

    impl Scene {
        fn new() -> Self {
            let now = Duration::from_secs(100);
            Self {
                connection: Connection::new(Token::new("token".to_owned()), now, || 1.0),
                now,
            }
        }

        /// One that has a session.
        fn online() -> Self {
            let mut scene = Self::new();
            scene.connection.opened(scene.now);
            scene.hear(&ready("s1"));
            scene.did();
            scene.told();
            scene
        }

        fn hear(&mut self, event: &Value) {
            self.connection.received(&event.to_string(), self.now);
        }

        fn pass(&mut self, time: Duration) {
            self.now += time;
            self.connection.wake(self.now);
        }

        /// What it asked for since the last time, with what it sent as JSON.
        fn did(&mut self) -> Vec<Value> {
            std::iter::from_fn(|| self.connection.next_action())
                .map(|action| match action {
                    Action::Open => json!("open"),
                    Action::Close => json!("close"),
                    Action::Send(text) => serde_json::from_str(&text).unwrap(),
                })
                .collect()
        }

        fn told(&mut self) -> Vec<&'static str> {
            std::iter::from_fn(|| self.connection.next_notice())
                .map(|notice| match notice {
                    Notice::Event(event) if matches!(*event, ServerEvent::Ready(_)) => "ready",
                    Notice::Event(_) => "event",
                    Notice::Refused => "refused",
                    Notice::Incompatible => "incompatible",
                    Notice::Online(true) => "online",
                    Notice::Online(false) => "offline",
                })
                .collect()
        }
    }

    fn ready(session: &str) -> Value {
        json!({
            "type": "ready", "session": session,
            "user": {
                "id": "1", "username": "alice", "displayName": null, "avatar": null,
                "banner": null, "accentColor": null, "avatarColor": null, "bio": null,
                "status": "online", "customStatus": null, "isAdmin": false, "isBot": false,
                "discoverable": false, "profileUpdatedAt": 0, "createdAt": 0,
            },
            "spaces": [], "dmChannels": [], "folders": [], "spaceLayout": null,
            "sidebarDms": [], "readStates": [], "unreadCounts": {}, "unreadMentionCounts": {},
            "voiceStates": {}, "voiceChannelElapsedSeconds": {}, "voiceUserStates": {},
            "spaceVoiceStates": {}, "activeCalls": [], "userActivities": {},
            "supportsPoke": true, "supportsGames": true, "supportsSendKeys": true,
        })
    }

    fn typing() -> Value {
        json!({ "type": "typing", "channelId": "2", "userId": "3", "username": "bob" })
    }

    #[test]
    fn a_new_connection_says_who_it_is_and_gets_a_session() {
        let mut scene = Scene::new();
        assert_eq!(scene.did(), [json!("open")]);

        scene.connection.opened(scene.now);
        assert_eq!(
            scene.did(),
            [json!({ "type": "auth", "token": "token", "resumable": true })]
        );
        assert!(!scene.connection.is_online());

        scene.hear(&ready("s1"));
        assert_eq!(scene.told(), ["online", "ready"]);
        assert!(scene.connection.is_online());
    }

    #[test]
    fn after_a_break_it_goes_on_after_the_last_event_it_counted() {
        let mut scene = Scene::online();
        scene.hear(&typing());
        scene.hear(&json!({ "type": "from_the_future", "x": 1 }));
        scene.hear(&json!({ "type": "pong" }));
        assert_eq!(scene.told(), ["event"]);

        scene.connection.closed(scene.now);
        assert_eq!(scene.told(), ["offline"]);
        scene.pass(SECOND);
        scene.connection.opened(scene.now);
        assert_eq!(
            scene.did(),
            [
                json!("open"),
                json!({ "type": "resume", "token": "token", "session": "s1", "seen": 2 }),
            ]
        );

        scene.hear(&json!({ "type": "resumed" }));
        scene.hear(&typing());
        scene.pass(HEARTBEAT);
        assert_eq!(scene.did(), [json!({ "type": "ping", "seen": 3 })]);
    }

    #[test]
    fn a_new_session_counts_from_the_start() {
        let mut scene = Scene::online();
        scene.hear(&typing());

        scene.hear(&ready("s2"));
        scene.pass(HEARTBEAT);

        assert_eq!(scene.did(), [json!({ "type": "ping", "seen": 0 })]);
    }

    #[test]
    fn it_waits_longer_each_time_and_starts_over_once_it_is_in() {
        let mut scene = Scene::new();
        let mut waits = Vec::new();
        for _ in 0..7 {
            scene.connection.closed(scene.now);
            let retry_at = scene.connection.deadline().unwrap();
            let wait = retry_at.saturating_sub(scene.now);
            waits.push(wait.as_secs());
            scene.pass(wait);
        }
        assert_eq!(waits, [1, 2, 4, 8, 16, 30, 30]);

        scene.connection.opened(scene.now);
        scene.hear(&ready("s1"));
        scene.connection.closed(scene.now);
        assert_eq!(scene.connection.deadline(), Some(scene.now + SECOND));
    }

    #[test]
    fn part_of_the_wait_is_chance() {
        let now = Duration::ZERO;
        let mut connection = Connection::new(Token::new("token".to_owned()), now, || 0.0);

        connection.closed(now);

        assert_eq!(connection.deadline(), Some(SECOND / 2));
    }

    #[test]
    fn a_connection_that_says_nothing_any_more_is_replaced() {
        let mut scene = Scene::online();
        for _ in 0..SILENT_BEATS {
            scene.pass(HEARTBEAT);
        }
        assert_eq!(scene.did().len(), 3, "it asked three times");
        assert_eq!(scene.told(), [""; 0]);

        scene.pass(HEARTBEAT);
        assert_eq!(scene.did(), [json!("open")]);
        assert_eq!(scene.told(), ["offline"]);
    }

    #[test]
    fn a_computer_that_slept_does_not_give_up_its_connection_at_once() {
        let mut scene = Scene::online();

        scene.pass(Duration::from_hours(8));
        scene.pass(Duration::ZERO);

        assert_eq!(scene.did(), [json!({ "type": "ping", "seen": 0 })]);
    }

    #[test]
    fn after_the_network_changed_an_answer_has_to_come_soon() {
        let mut scene = Scene::online();
        scene.connection.check(true, scene.now);
        scene.connection.check(true, scene.now);
        assert_eq!(scene.did().len(), 1, "one question is enough");

        scene.hear(&json!({ "type": "pong" }));
        scene.pass(PROBE);
        assert_eq!(scene.did(), [""; 0]);

        scene.connection.check(true, scene.now);
        scene.did();
        scene.pass(PROBE);
        assert_eq!(scene.did(), [json!("open")]);
    }

    #[test]
    fn a_probe_that_ended_while_the_computer_slept_is_asked_again() {
        let mut scene = Scene::online();
        scene.connection.check(true, scene.now);
        scene.did();

        scene.pass(PROBE * 5);

        assert_eq!(scene.did(), [json!({ "type": "ping", "seen": 0 })]);
    }

    #[test]
    fn coming_back_to_the_app_asks_only_after_silence() {
        let mut scene = Scene::online();
        scene.connection.check(false, scene.now);
        assert_eq!(scene.did(), [""; 0]);

        scene.connection.check(false, scene.now + RECENTLY);
        assert_eq!(scene.did().len(), 1);
    }

    #[test]
    fn coming_back_to_the_app_ends_the_wait_for_the_next_attempt() {
        let mut scene = Scene::online();
        scene.connection.closed(scene.now);

        scene.connection.check(false, scene.now);
        assert_eq!(scene.did(), [json!("open")]);

        scene.connection.check(false, scene.now + SECOND);
        assert_eq!(scene.did(), [""; 0], "the attempt is fresh");
        scene.connection.check(false, scene.now + PROBE);
        assert_eq!(scene.did(), [json!("open")]);
    }

    #[rstest]
    #[case("unauthorized")]
    #[case("a_code_from_the_future")]
    fn a_refused_token_is_told_and_tried_again(#[case] code: &str) {
        let mut scene = Scene::new();
        scene.connection.opened(scene.now);

        scene.hear(&json!({ "type": "error", "message": "No.", "code": code }));
        assert_eq!(scene.told()[0], "refused");

        scene.connection.closed(scene.now);
        assert!(scene.connection.deadline().is_some());
    }

    #[test]
    fn a_session_that_cannot_be_read_is_told() {
        let mut scene = Scene::new();
        scene.connection.opened(scene.now);

        scene.hear(&json!({ "type": "ready", "user": 5 }));

        assert_eq!(scene.told(), ["incompatible"]);
        assert!(!scene.connection.is_online());
    }

    #[test]
    fn nothing_is_sent_without_a_session() {
        let mut scene = Scene::new();
        assert!(!scene.connection.send(&ClientEvent::VoiceLeave {}));
        scene.connection.opened(scene.now);
        assert!(!scene.connection.send(&ClientEvent::VoiceLeave {}));

        scene.hear(&ready("s1"));
        scene.did();
        assert!(scene.connection.send(&ClientEvent::VoiceLeave {}));
        assert_eq!(scene.did(), [json!({ "type": "voice_leave" })]);
    }

    #[test]
    fn a_stopped_connection_stays_stopped() {
        let mut scene = Scene::online();

        scene.connection.stop();
        assert_eq!(scene.did(), [json!("close")]);
        assert_eq!(scene.told(), ["offline"]);

        scene.connection.closed(scene.now);
        scene.connection.check(true, scene.now);
        scene.connection.opened(scene.now);
        scene.hear(&typing());
        scene.pass(HEARTBEAT);
        assert_eq!(scene.did(), [""; 0]);
        assert_eq!(scene.told(), [""; 0]);
        assert_eq!(scene.connection.deadline(), None);
    }
}
