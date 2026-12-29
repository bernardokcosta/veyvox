use std::{
    collections::{BTreeMap, BTreeSet, HashMap, VecDeque},
    time::Duration,
};

use serde_json::Value;
use veyvox_protocol::games::Admission;

use super::{
    Do, Heard, NoAdmission, Parcel, Peer, People, Route, State, To, Trouble, Way,
    limit::Limit,
    quality::{Meter, PING},
    wire::{self, Data, EVERYBODY, GAME, MAX_RELIABLE, MOST_FAST, Message, Roster},
};

/// Without an answer over UDP for this long, the network lets none through.
const DIRECT_PATIENCE: Duration = Duration::from_millis(2_500);
const RELAY_PATIENCE: Duration = Duration::from_secs(8);
/// Waits between attempts. The last one repeats.
const RETRIES: [Duration; 4] = [
    Duration::ZERO,
    Duration::from_millis(250),
    Duration::from_secs(1),
    Duration::from_secs(2),
];
const CONGESTED_AFTER: Duration = Duration::from_millis(50);
/// How often a game hears how good its connection is.
const STATE: Duration = Duration::from_secs(1);
/// At most one error of each kind in this time.
const ERROR: Duration = Duration::from_secs(1);

/// Where an attempt is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Step {
    /// The next one begins then.
    Waiting(Duration),
    /// The server is asked.
    Asking,
    /// It connects.
    Connecting,
    /// There is a connection, but not everything is known yet if the session is not open.
    Connected,
}

/// The connection of one game to the other players and to its rules on the server. Times
/// are those since some moment, always the same.
#[derive(Debug)]
pub struct Session {
    state: State,
    step: Step,
    failures: usize,
    /// Whether this client can only go through the server.
    has_only_relay: bool,
    uses_relay: bool,
    roster: Option<Roster>,
    people: People,
    seats: BTreeMap<String, u8>,
    players: HashMap<u8, String>,
    quality: Meter,
    limit: Limit,
    errors: BTreeMap<Trouble, Duration>,
    next_ping: Duration,
    next_state: Duration,
    behind_since: Option<Duration>,
    is_congested: bool,
    told: Option<Heard>,
    todo: VecDeque<Do>,
}

impl Session {
    /// Begins one, which connects as soon as somebody does what it says.
    #[must_use]
    pub fn new(people: People, has_only_relay: bool, now: Duration) -> Self {
        let mut session = Self {
            state: State::Reconnecting,
            step: Step::Waiting(now),
            failures: 0,
            has_only_relay,
            uses_relay: has_only_relay,
            roster: None,
            people,
            seats: BTreeMap::new(),
            players: HashMap::new(),
            quality: Meter::default(),
            limit: Limit::new(now),
            errors: BTreeMap::new(),
            next_ping: now + PING,
            next_state: now + STATE,
            behind_since: None,
            is_congested: false,
            told: None,
            todo: VecDeque::new(),
        };
        session.tell_state(now);
        session.go_on(now);
        session
    }

    /// The next thing to do, until there is nothing. Asked after everything that is said.
    pub fn take(&mut self) -> Option<Do> {
        self.todo.pop_front()
    }

    /// Whether everything arrives.
    #[must_use]
    pub const fn is_open(&self) -> bool {
        matches!(self.state, State::Open)
    }

    /// Whether it is over, and nothing brings it back.
    #[must_use]
    pub const fn is_closed(&self) -> bool {
        matches!(self.state, State::Closed)
    }

    /// Time went by, about [`TICK`](super::TICK). `is_behind` says whether fast messages
    /// wait to be sent.
    pub fn tick(&mut self, is_behind: bool, now: Duration) {
        if self.is_closed() {
            return;
        }
        self.go_on(now);
        if now >= self.next_ping {
            self.next_ping = now + PING;
            if self.is_open() {
                self.quality.sent(now);
                self.todo
                    .push_back(Do::Send(wire::ping(Meter::mark(now)), Way::Fast));
            }
        }
        self.watch_congestion(is_behind, now);
        if now >= self.next_state {
            self.next_state = now + STATE;
            self.tell_state(now);
        }
    }

    fn go_on(&mut self, now: Duration) {
        if matches!(self.step, Step::Waiting(until) if now >= until) {
            self.step = Step::Asking;
            self.todo.push_back(Do::Admit);
        }
    }

    fn wait(&mut self, now: Duration) {
        self.failures += 1;
        self.step = Step::Waiting(now + RETRIES[self.failures.min(RETRIES.len() - 1)]);
    }

    /// The server lets somebody in, or not.
    pub fn admitted(&mut self, answer: Result<Admission, NoAdmission>, now: Duration) {
        if self.is_closed() || self.step != Step::Asking {
            return;
        }
        match answer {
            Ok(admission) => {
                // Who is there is new with every connection.
                self.roster = None;
                self.step = Step::Connecting;
                let (route, patience) = if self.uses_relay {
                    (Route::Relay, RELAY_PATIENCE)
                } else {
                    (Route::Direct, DIRECT_PATIENCE)
                };
                self.todo.push_back(Do::Connect(admission, route, patience));
            }
            Err(NoAdmission::Later) => self.wait(now),
            Err(NoAdmission::Closed) => self.end(Trouble::Closed, now),
            Err(NoAdmission::NotPermitted) => self.end(Trouble::NotPermitted, now),
        }
    }

    fn end(&mut self, trouble: Trouble, now: Duration) {
        self.fail(trouble, now);
        self.close(now);
    }

    /// There is a connection.
    pub fn connected(&mut self, now: Duration) {
        if self.is_closed() || self.step != Step::Connecting {
            return;
        }
        self.step = Step::Connected;
        self.settle(now);
    }

    /// There is none any more, or it did not come about.
    pub fn lost(&mut self, now: Duration) {
        if self.is_closed() {
            return;
        }
        match self.step {
            Step::Connecting => {
                // The next attempt goes the other way. Once a way works, it stays the first.
                self.uses_relay = self.has_only_relay || !self.uses_relay;
                self.wait(now);
            }
            Step::Connected => {
                self.state = State::Reconnecting;
                self.is_congested = false;
                self.quality.forget();
                self.failures = 0;
                self.step = Step::Waiting(now);
                self.tell_state(now);
                self.go_on(now);
            }
            Step::Waiting(_) | Step::Asking => {}
        }
    }

    /// Ends it.
    pub fn close(&mut self, now: Duration) {
        if self.is_closed() {
            return;
        }
        self.state = State::Closed;
        self.todo.push_back(Do::HangUp);
        self.tell_state(now);
    }

    /// The game asked again, so it gets the whole picture again.
    pub fn repeat(&mut self, now: Duration) {
        self.told = None;
        self.tell_state(now);
        self.tell_peers();
    }

    /// Names or pictures changed, or somebody came.
    pub fn set_people(&mut self, people: People) {
        self.people = people;
        self.tell_peers();
    }

    /// Says another player how to connect directly.
    pub fn signal(&mut self, to: &str, signal: &Value) {
        if let Some(seat) = self.seats.get(to)
            && self.step == Step::Connected
        {
            let message = wire::signal(*seat, signal);
            self.todo.push_back(Do::Send(message, Way::Reliable));
        }
    }

    /// The game sends something.
    pub fn send(&mut self, parcel: &Parcel, now: Duration) {
        let Parcel { to, way, data } = parcel;
        let size = data.as_bytes().len();
        let most = match way {
            Way::Fast => MOST_FAST,
            Way::Reliable => MAX_RELIABLE,
        };
        if size > most {
            self.fail(Trouble::TooLarge, now);
            return;
        }
        if !self.is_open() {
            // An old position is worth nothing. A lost reliable message is, so the game hears
            // of it and decides what to say once it is back.
            if *way == Way::Reliable || self.is_closed() {
                self.fail(Trouble::Closed, now);
            }
            return;
        }

        for seat in self.seats_of(to, now) {
            if !self.limit.take(size, now) {
                self.fail(Trouble::RateLimited, now);
                return;
            }
            self.todo.push_back(Do::Send(wire::data(seat, data), *way));
        }
    }

    /// The seats a message goes to; one that stands for all where it can.
    fn seats_of(&mut self, to: &To, now: Duration) -> Vec<u8> {
        let people = match to {
            To::All => return vec![EVERYBODY],
            To::Game => {
                let is_there = self
                    .roster
                    .as_ref()
                    .is_some_and(|roster| roster.ticks_per_second.is_some());
                if is_there {
                    return vec![GAME];
                }
                self.fail(Trouble::NotPeer, now);
                return Vec::new();
            }
            To::People(people) => people,
        };
        let own = self.roster.as_ref().map(|roster| roster.seat);
        let mut wanted = BTreeSet::new();
        for person in people {
            match self.seats.get(person) {
                Some(seat) if Some(*seat) != own => {
                    wanted.insert(*seat);
                }
                _ => self.fail(Trouble::NotPeer, now),
            }
        }
        let others = self.seats.len().saturating_sub(1);
        if others > 1 && wanted.len() == others {
            vec![EVERYBODY]
        } else {
            wanted.into_iter().collect()
        }
    }

    /// Something arrived.
    pub fn receive(&mut self, message: &[u8], way: Way, now: Duration) {
        if self.is_closed() {
            return;
        }
        match Message::read(message) {
            Some(Message::Data(seat, data)) => self.deliver(seat, way, data),
            Some(Message::Pong(mark)) => self.quality.answered(mark, now),
            Some(Message::Signal(seat, signal)) => {
                if let Some(from) = self.players.get(&seat) {
                    self.todo.push_back(Do::Signal(from.clone(), signal));
                }
            }
            Some(Message::Roster(roster)) => {
                let seated = |it: &wire::Seated| (it.user_id.clone(), it.seat);
                self.seats = roster.players.iter().map(seated).collect();
                self.players = self
                    .seats
                    .iter()
                    .map(|(person, seat)| (*seat, person.clone()))
                    .collect();
                self.roster = Some(roster);
                self.settle(now);
                self.tell_peers();
            }
            None => {}
        }
    }

    fn deliver(&mut self, seat: u8, way: Way, data: Data) {
        let from = if seat == GAME {
            Some("game")
        } else {
            self.players.get(&seat).map(String::as_str)
        };
        if let Some(from) = from {
            let from = from.to_owned();
            self.todo
                .push_back(Do::Tell(Heard::Message { from, way, data }));
        }
    }

    /// Open is it once there is a connection and we know who else is there.
    fn settle(&mut self, now: Duration) {
        if self.state == State::Reconnecting
            && self.step == Step::Connected
            && self.roster.is_some()
        {
            self.state = State::Open;
            self.failures = 0;
            self.tell_state(now);
        }
    }

    fn tell_peers(&mut self) {
        let Some(roster) = &self.roster else {
            return;
        };
        let peers = roster
            .players
            .iter()
            .filter(|player| player.seat != roster.seat)
            .map(|player| {
                let person = self.people.get(&player.user_id);
                Peer {
                    user_id: player.user_id.clone(),
                    display_name: person.map_or_else(String::new, |it| it.display_name.clone()),
                    avatar_url: person.and_then(|it| it.avatar_url.clone()),
                    is_connected: player.is_connected,
                    seat: player.seat,
                }
            })
            .collect();
        let peers = Heard::Peers {
            peers,
            seat: roster.seat,
            ticks_per_second: roster.ticks_per_second,
        };
        self.todo.push_back(Do::Tell(peers));
    }

    fn tell_state(&mut self, now: Duration) {
        let quality = self.is_open().then(|| self.quality.read(now)).flatten();
        let state = Heard::State {
            state: self.state,
            is_congested: self.is_open() && self.is_congested,
            rtt_ms: quality.map(|(round_trip, _)| round_trip),
            loss_percent: quality.map(|(_, lost)| lost),
        };
        if self.told.as_ref() != Some(&state) {
            self.told = Some(state.clone());
            self.todo.push_back(Do::Tell(state));
        }
    }

    fn watch_congestion(&mut self, is_behind: bool, now: Duration) {
        self.behind_since = is_behind.then(|| self.behind_since.unwrap_or(now));
        let is_congested = self
            .behind_since
            .is_some_and(|since| now.saturating_sub(since) >= CONGESTED_AFTER);
        if is_congested != self.is_congested {
            self.is_congested = is_congested;
            self.tell_state(now);
        }
    }

    fn fail(&mut self, code: Trouble, now: Duration) {
        let is_new = self
            .errors
            .get(&code)
            .is_none_or(|last| now.saturating_sub(*last) >= ERROR);
        if is_new {
            self.errors.insert(code, now);
            self.todo.push_back(Do::Tell(Heard::Error { code }));
        }
    }
}

#[cfg(test)]
mod tests;
