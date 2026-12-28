//! Who is connected, and how they are told things.
//!
//! A [`Session`] is what one client sees: a row of events, numbered by their
//! place. It is not the connection. When that breaks, a resumable session stays
//! for [`RESUME_TIME`], collects what happens, and a new connection goes on where
//! the old one stopped. The client counts the events it got, so nothing has to be
//! added to an event, and one that goes to many is written once.

use std::{
    collections::{HashMap, HashSet, VecDeque},
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};

use base64::{Engine as _, prelude::BASE64_URL_SAFE_NO_PAD};
use bytes::Bytes;
use parking_lot::{Mutex, RwLock};
use tokio::sync::Notify;
use veyvox_domain::ids::{ConversationId, SpaceId, UserId};
use veyvox_protocol::ServerEvent;

use crate::facts::Facts;

/// How long a session waits for a new connection.
pub const RESUME_TIME: Duration = Duration::from_secs(60);
/// Events a session holds that the client may not have. Whoever is further behind
/// starts over, which is cheaper than catching up.
const MAX_EVENTS: usize = 4096;
/// The same in bytes.
const MAX_BYTES: usize = 8 * 1024 * 1024;

/// Whom an event is for. Looked up when it is told, so what was announced before a
/// change in one write still reaches those the change takes away.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Audience {
    /// One account, wherever it is connected.
    User(UserId),
    /// These accounts.
    Users(Vec<UserId>),
    /// Everybody in a space.
    Space(SpaceId),
    /// Everybody who can see a channel of a space.
    Channel(ConversationId),
    /// Everybody in a direct conversation.
    Dm(ConversationId),
    /// Everybody who sees an account somewhere, and the account itself.
    AcquaintancesOf(UserId),
    /// Everybody.
    All,
}

/// All sessions. Cheap to clone; all clones are the same.
#[derive(Clone)]
pub struct Hub(Arc<Inner>);

struct Inner {
    facts: Facts,
    next_id: AtomicU64,
    sessions: RwLock<Sessions>,
}

#[derive(Default)]
struct Sessions {
    by_user: HashMap<UserId, Vec<Arc<Session>>>,
    by_key: HashMap<String, Arc<Session>>,
}

/// One client and what it was told.
pub struct Session {
    /// Tells sessions apart.
    pub id: u64,
    /// Whose it is.
    pub user_id: UserId,
    /// What to say to resume it, for a session that can be.
    pub key: Option<String>,
    outbox: Mutex<Outbox>,
    wake: Notify,
}

#[derive(Default)]
struct Outbox {
    /// What was not acknowledged yet, sent or not.
    events: VecDeque<Bytes>,
    /// How many events came before the first of them.
    forgotten: u64,
    /// How many events were handed to a connection.
    sent: u64,
    bytes: usize,
    /// Which connection reads it. A new one ends the old one.
    connection: u64,
    is_connected: bool,
    end: Option<End>,
}

/// Why a session is over.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum End {
    /// The client did not keep up.
    TooSlow,
    /// The account may not be here any more: deleted, or its password changed.
    SignedOut,
    /// Nobody came back for it.
    Abandoned,
    /// The server stops. The client should come back in a moment.
    Restarting,
}

/// What a connection gets from [`Session::next`].
#[derive(Debug, PartialEq, Eq)]
pub enum Next {
    /// The next event.
    Event(Bytes),
    /// The session is over.
    Ended(End),
    /// Another connection took the session.
    Replaced,
}

impl Outbox {
    fn push(&mut self, event: Bytes) {
        self.bytes += event.len();
        self.events.push_back(event);

        if self.events.len() > MAX_EVENTS || self.bytes > MAX_BYTES {
            self.make_room();
        }
    }

    /// Forgets what was sent, oldest first, until it fits. If what was not sent
    /// alone is too much, the session ends.
    fn make_room(&mut self) {
        while self.events.len() > MAX_EVENTS || self.bytes > MAX_BYTES {
            if self.forgotten == self.sent {
                self.finish(End::TooSlow);
                return;
            }
            self.forget_first();
        }
    }

    fn forget_first(&mut self) {
        if let Some(event) = self.events.pop_front() {
            self.bytes -= event.len();
            self.forgotten += 1;
        }
    }

    fn finish(&mut self, end: End) {
        self.end.get_or_insert(end);
        self.events.clear();
        self.bytes = 0;
    }

    fn next(&mut self) -> Option<Bytes> {
        let index = usize::try_from(self.sent - self.forgotten).ok()?;
        let event = self.events.get(index)?.clone();
        self.sent += 1;
        Some(event)
    }
}

impl Session {
    /// Tells this client alone.
    pub fn send(&self, event: &ServerEvent) {
        if let Some(event) = encode(event) {
            self.push(event);
        }
    }

    /// Waits for the next event for `connection`.
    pub async fn next(&self, connection: u64) -> Next {
        loop {
            // Registered before looking, so that nothing is missed in between.
            let woken = self.wake.notified();
            tokio::pin!(woken);
            woken.as_mut().enable();

            {
                let mut outbox = self.outbox.lock();
                if outbox.connection != connection {
                    return Next::Replaced;
                }
                if let Some(end) = outbox.end {
                    return Next::Ended(end);
                }
                if let Some(event) = outbox.next() {
                    if self.key.is_none() {
                        outbox.forget_first();
                    }
                    return Next::Event(event);
                }
            }

            woken.await;
        }
    }

    /// The next event for `connection`, if there is one already.
    pub fn next_now(&self, connection: u64) -> Option<Bytes> {
        let mut outbox = self.outbox.lock();
        if outbox.connection != connection || outbox.end.is_some() {
            return None;
        }

        let event = outbox.next()?;
        if self.key.is_none() {
            outbox.forget_first();
        }
        Some(event)
    }

    /// The client has `seen` events, so they need not be kept.
    pub fn acknowledge(&self, seen: u64) {
        let mut outbox = self.outbox.lock();
        while outbox.forgotten < seen.min(outbox.sent) {
            outbox.forget_first();
        }
    }

    /// Ends the session.
    pub fn end(&self, end: End) {
        self.outbox.lock().finish(end);
        self.wake.notify_waiters();
    }

    fn push(&self, event: Bytes) {
        let mut outbox = self.outbox.lock();
        if outbox.end.is_none() {
            outbox.push(event);
        }
        drop(outbox);
        self.wake.notify_waiters();
    }

    /// Gives the session to a new connection, which goes on after `seen` events.
    fn connect(&self, seen: u64) -> Option<u64> {
        let mut outbox = self.outbox.lock();
        if outbox.end.is_some() || seen < outbox.forgotten || seen > outbox.sent {
            return None;
        }

        outbox.sent = seen;
        outbox.connection += 1;
        outbox.is_connected = true;
        let connection = outbox.connection;
        drop(outbox);
        self.wake.notify_waiters();
        Some(connection)
    }

    /// Whether `connection` was still the one of the session.
    fn disconnect(&self, connection: u64) -> bool {
        let mut outbox = self.outbox.lock();
        if outbox.connection != connection {
            return false;
        }
        outbox.is_connected = false;
        true
    }

    /// Whether nobody came back after `connection`.
    pub(crate) fn is_waiting(&self, connection: u64) -> bool {
        let outbox = self.outbox.lock();
        outbox.connection == connection && !outbox.is_connected
    }
}

impl Hub {
    pub(crate) fn new(facts: Facts) -> Self {
        Self(Arc::new(Inner {
            facts,
            next_id: AtomicU64::new(1),
            sessions: RwLock::default(),
        }))
    }

    /// Starts a session and its first connection. It gets events from now on.
    #[must_use]
    pub fn start(&self, user_id: UserId, resumable: bool) -> (Arc<Session>, u64) {
        let key = resumable.then(|| BASE64_URL_SAFE_NO_PAD.encode(rand::random::<[u8; 24]>()));
        let session = Arc::new(Session {
            id: self.0.next_id.fetch_add(1, Ordering::Relaxed),
            user_id,
            key,
            outbox: Mutex::new(Outbox {
                connection: 1,
                is_connected: true,
                ..Outbox::default()
            }),
            wake: Notify::new(),
        });

        let mut sessions = self.0.sessions.write();
        sessions
            .by_user
            .entry(user_id)
            .or_default()
            .push(Arc::clone(&session));
        if let Some(key) = &session.key {
            sessions.by_key.insert(key.clone(), Arc::clone(&session));
        }
        (session, 1)
    }

    /// Connects to a session again, after `seen` events. `None` if it is over or
    /// does not have what comes after them.
    #[must_use]
    pub fn resume(&self, user_id: UserId, key: &str, seen: u64) -> Option<(Arc<Session>, u64)> {
        let session = self
            .0
            .sessions
            .read()
            .by_key
            .get(key)
            .filter(|session| session.user_id == user_id)
            .cloned()?;
        let connection = session.connect(seen)?;
        Some((session, connection))
    }

    /// A connection of the session ended. Returns whether the session is without
    /// one now; it is over if it cannot be resumed.
    pub fn disconnect(&self, session: &Session, connection: u64) -> bool {
        if !session.disconnect(connection) {
            return false;
        }
        if session.key.is_none() {
            self.remove(session);
        }
        true
    }

    /// Ends the session if nobody came back after `connection`, and returns whether it
    /// did.
    pub fn abandon(&self, session: &Session, connection: u64) -> bool {
        let is_over = session.is_waiting(connection);
        if is_over {
            session.end(End::Abandoned);
            self.remove(session);
        }
        is_over
    }

    /// Ends every session of an account.
    pub fn sign_out(&self, user_id: UserId) {
        let ended = {
            let mut sessions = self.0.sessions.write();
            let ended = sessions.by_user.remove(&user_id).unwrap_or_default();
            sessions
                .by_key
                .retain(|_, session| session.user_id != user_id);
            ended
        };
        for session in ended {
            session.end(End::SignedOut);
        }
    }

    /// Ends every session, because the server stops.
    pub fn close(&self) {
        let ended = std::mem::take(&mut *self.0.sessions.write());
        for session in ended.by_user.into_values().flatten() {
            session.end(End::Restarting);
        }
    }

    /// Whether somebody has a session, connected or waiting for a connection.
    #[must_use]
    pub fn has_session(&self, user_id: UserId) -> bool {
        self.0.sessions.read().by_user.contains_key(&user_id)
    }

    /// Whether somebody is connected right now.
    #[must_use]
    pub fn is_connected(&self, user_id: UserId) -> bool {
        self.0
            .sessions
            .read()
            .by_user
            .get(&user_id)
            .is_some_and(|sessions| {
                sessions
                    .iter()
                    .any(|session| session.outbox.lock().is_connected)
            })
    }

    /// How many sessions there are, and of how many accounts.
    #[must_use]
    pub fn count(&self) -> (usize, usize) {
        let sessions = self.0.sessions.read();
        (
            sessions.by_user.values().map(Vec::len).sum(),
            sessions.by_user.len(),
        )
    }

    /// How many sessions have a connection now, and of how many accounts.
    #[must_use]
    pub fn connected(&self) -> (usize, usize) {
        let sessions = self.0.sessions.read();
        let connected = sessions.by_user.values().map(|sessions| {
            sessions
                .iter()
                .filter(|session| session.outbox.lock().is_connected)
                .count()
        });
        connected
            .filter(|count| *count > 0)
            .fold((0, 0), |(connections, accounts), count| {
                (connections + count, accounts + 1)
            })
    }

    /// Tells everybody in the audience.
    pub fn publish(&self, audience: &Audience, event: &ServerEvent) {
        self.publish_except(audience, None, event);
    }

    /// Tells everybody in the audience but one account.
    pub fn publish_except(&self, audience: &Audience, except: Option<UserId>, event: &ServerEvent) {
        let reached = self.reach(audience, except);
        if reached.is_empty() {
            return;
        }

        if let Some(event) = encode(event) {
            for session in reached {
                session.push(event.clone());
            }
        }
    }

    /// Tells each account in the audience something of its own. `event_for` is asked
    /// once for each account that is connected.
    pub fn publish_each(
        &self,
        audience: &Audience,
        mut event_for: impl FnMut(UserId) -> Option<ServerEvent>,
    ) {
        let mut reached = self.reach(audience, None);
        reached.sort_unstable_by_key(|session| session.user_id);

        for sessions in reached.chunk_by(|a, b| a.user_id == b.user_id) {
            let event = sessions
                .first()
                .and_then(|session| event_for(session.user_id));
            if let Some(event) = event.as_ref().and_then(encode) {
                for session in sessions {
                    session.push(event.clone());
                }
            }
        }
    }

    /// Tells one account.
    pub fn tell(&self, user_id: UserId, event: &ServerEvent) {
        self.publish(&Audience::User(user_id), event);
    }

    /// Tells one session of an account, if it is still there.
    pub fn tell_session(&self, user_id: UserId, session_id: u64, event: &ServerEvent) {
        let session = self.session(user_id, session_id);
        if let Some(session) = session {
            session.send(event);
        }
    }

    /// Whether a session has a connection right now.
    #[must_use]
    pub fn is_session_connected(&self, user_id: UserId, session_id: u64) -> bool {
        self.session(user_id, session_id)
            .is_some_and(|session| session.outbox.lock().is_connected)
    }

    fn session(&self, user_id: UserId, session_id: u64) -> Option<Arc<Session>> {
        self.0
            .sessions
            .read()
            .by_user
            .get(&user_id)?
            .iter()
            .find(|session| session.id == session_id)
            .cloned()
    }

    /// The accounts of the audience that have a session.
    #[must_use]
    pub fn present(&self, audience: &Audience) -> HashSet<UserId> {
        self.reach(audience, None)
            .into_iter()
            .map(|session| session.user_id)
            .collect()
    }

    fn reach(&self, audience: &Audience, except: Option<UserId>) -> Vec<Arc<Session>> {
        let sessions = self.0.sessions.read();
        let mut reached = Vec::new();
        let mut add = |user_id: &UserId| {
            if Some(*user_id) != except {
                reached.extend(sessions.by_user.get(user_id).into_iter().flatten().cloned());
            }
        };

        match audience {
            Audience::User(user_id) => add(user_id),
            Audience::Users(users) => users.iter().for_each(&mut add),
            Audience::Dm(id) => {
                if let Some(dm) = self.0.facts.dm(*id) {
                    dm.member_ids().for_each(|user_id| add(&user_id));
                }
            }
            Audience::AcquaintancesOf(user_id) => {
                add(user_id);
                self.0
                    .facts
                    .acquaintances(*user_id)
                    .iter()
                    .for_each(&mut add);
            }
            Audience::All => sessions.by_user.keys().for_each(&mut add),
            Audience::Space(id) => {
                if let Some(space) = self.0.facts.space(*id) {
                    let is_member = |user_id: &&UserId| space.members.contains_key(*user_id);
                    sessions.by_user.keys().filter(is_member).for_each(&mut add);
                }
            }
            Audience::Channel(id) => {
                if let Some(space) = self.0.facts.space_of(*id) {
                    let sees = |user_id: &&UserId| {
                        space.members.contains_key(*user_id)
                            && space.can_view(*id, **user_id, self.0.facts.is_admin(**user_id))
                    };
                    sessions.by_user.keys().filter(sees).for_each(&mut add);
                }
            }
        }

        reached
    }

    fn remove(&self, session: &Session) {
        let mut sessions = self.0.sessions.write();
        if let Some(own) = sessions.by_user.get_mut(&session.user_id) {
            own.retain(|other| other.id != session.id);
            if own.is_empty() {
                sessions.by_user.remove(&session.user_id);
            }
        }
        if let Some(key) = &session.key {
            sessions.by_key.remove(key);
        }
    }
}

/// The event as it goes over the wire.
#[must_use]
pub fn encode(event: &ServerEvent) -> Option<Bytes> {
    match serde_json::to_vec(event) {
        Ok(json) => Some(json.into()),
        Err(error) => {
            tracing::error!(%error, "an event cannot be written as JSON");
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALICE: UserId = UserId::new(1);
    const BOB: UserId = UserId::new(2);

    fn event(number: u64) -> ServerEvent {
        ServerEvent::SpaceAccessChanged {
            space_id: veyvox_domain::ids::SpaceId::new(number),
        }
    }

    async fn numbers(session: &Session, connection: u64, count: usize) -> Vec<String> {
        let mut numbers = Vec::new();
        for _ in 0..count {
            match session.next(connection).await {
                Next::Event(event) => {
                    let event: serde_json::Value = serde_json::from_slice(&event).unwrap();
                    numbers.push(event["spaceId"].as_str().unwrap().to_owned());
                }
                other => panic!("no event but {other:?}"),
            }
        }
        numbers
    }

    #[tokio::test]
    async fn an_event_reaches_every_session_of_its_audience_and_nobody_else() {
        let hub = Hub::new(Facts::default());
        let (phone, phone_connection) = hub.start(ALICE, false);
        let (desktop, desktop_connection) = hub.start(ALICE, true);
        let (bob, bob_connection) = hub.start(BOB, true);

        hub.tell(ALICE, &event(1));
        hub.publish_except(&Audience::All, Some(ALICE), &event(2));

        assert_eq!(numbers(&phone, phone_connection, 1).await, ["1"]);
        assert_eq!(numbers(&desktop, desktop_connection, 1).await, ["1"]);
        assert_eq!(numbers(&bob, bob_connection, 1).await, ["2"]);
    }

    #[tokio::test]
    async fn a_resumed_session_goes_on_after_what_the_client_saw() {
        let hub = Hub::new(Facts::default());
        let (session, connection) = hub.start(ALICE, true);
        for number in 1..=3 {
            hub.tell(ALICE, &event(number));
        }
        numbers(&session, connection, 3).await;
        hub.disconnect(&session, connection);
        hub.tell(ALICE, &event(4));

        let (resumed, connection) = hub
            .resume(ALICE, session.key.as_deref().unwrap(), 2)
            .unwrap();

        assert_eq!(numbers(&resumed, connection, 2).await, ["3", "4"]);
    }

    #[tokio::test]
    async fn a_new_connection_ends_the_old_one() {
        let hub = Hub::new(Facts::default());
        let (session, old) = hub.start(ALICE, true);
        let waiting = tokio::spawn({
            let session = Arc::clone(&session);
            async move { session.next(old).await }
        });

        hub.resume(ALICE, session.key.as_deref().unwrap(), 0)
            .unwrap();

        assert_eq!(waiting.await.unwrap(), Next::Replaced);
        assert!(!hub.disconnect(&session, old));
    }

    #[tokio::test]
    async fn what_the_client_acknowledged_cannot_be_asked_for_again() {
        let hub = Hub::new(Facts::default());
        let (session, connection) = hub.start(ALICE, true);
        for number in 1..=3 {
            hub.tell(ALICE, &event(number));
        }
        numbers(&session, connection, 3).await;
        session.acknowledge(2);

        let key = session.key.as_deref().unwrap();
        assert!(hub.resume(ALICE, key, 1).is_none());
        assert!(hub.resume(ALICE, key, 4).is_none());
        assert!(hub.resume(BOB, key, 2).is_none());
        assert!(hub.resume(ALICE, key, 2).is_some());
    }

    #[tokio::test]
    async fn a_client_that_does_not_keep_up_is_ended() {
        let hub = Hub::new(Facts::default());
        let (session, connection) = hub.start(ALICE, true);
        for number in 0..=MAX_EVENTS as u64 {
            hub.tell(ALICE, &event(number));
        }

        assert_eq!(session.next(connection).await, Next::Ended(End::TooSlow));
    }

    #[tokio::test]
    async fn a_client_that_reads_but_does_not_acknowledge_stays() {
        let hub = Hub::new(Facts::default());
        let (session, connection) = hub.start(ALICE, true);
        for number in 0..2 * MAX_EVENTS as u64 {
            hub.tell(ALICE, &event(number));
            numbers(&session, connection, 1).await;
        }

        assert_eq!(session.outbox.lock().events.len(), MAX_EVENTS);
    }

    #[test]
    fn a_session_is_abandoned_only_if_nobody_came_back() {
        let hub = Hub::new(Facts::default());
        let (session, first) = hub.start(ALICE, true);
        hub.disconnect(&session, first);
        let (_, second) = hub
            .resume(ALICE, session.key.as_deref().unwrap(), 0)
            .unwrap();

        hub.abandon(&session, first);
        assert!(hub.has_session(ALICE));

        hub.disconnect(&session, second);
        hub.abandon(&session, second);
        assert!(!hub.has_session(ALICE));
    }

    #[test]
    fn a_session_that_cannot_be_resumed_ends_with_its_connection() {
        let hub = Hub::new(Facts::default());
        let (session, connection) = hub.start(ALICE, false);

        assert!(hub.disconnect(&session, connection));
        assert!(!hub.has_session(ALICE));
    }

    #[tokio::test]
    async fn signing_out_ends_every_session_of_the_account() {
        let hub = Hub::new(Facts::default());
        let (session, connection) = hub.start(ALICE, true);
        let (bob, _) = hub.start(BOB, true);

        hub.sign_out(ALICE);

        assert_eq!(session.next(connection).await, Next::Ended(End::SignedOut));
        assert!(hub.has_session(BOB) && bob.outbox.lock().end.is_none());
    }
}
