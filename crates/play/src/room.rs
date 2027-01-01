//! Where the players of one game meet.

use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use bytes::Bytes;
use parking_lot::{Mutex, RwLock};
use tokio::sync::{Notify, mpsc};
use veyvox_domain::ids::UserId;
use veyvox_protocol::play::{Player, Roster};
use wtransport::{Connection, error::SendDatagramError};

use crate::{
    simulation::{Input, Inputs},
    wire::{self, Content, From, MAX_SEATS, Message, To, Way},
};

/// How much one answer counts in the distance to a player: an eighth.
const SMOOTH: u32 = 8;

fn microseconds(time: Duration) -> u64 {
    u64::try_from(time.as_micros()).unwrap_or(u64::MAX)
}

/// The time of a room, which goes on without a jump and never back.
pub(crate) struct Clock {
    /// Between two ticks. `None` if nothing is calculated here.
    period: Option<Duration>,
    /// The time at a moment, which is that of the last tick.
    last: Mutex<(Duration, Instant)>,
}

impl Clock {
    fn new(period: Option<Duration>) -> Self {
        Self {
            period,
            last: Mutex::new((Duration::ZERO, Instant::now())),
        }
    }

    /// A tick begins, and with it the time it stands for.
    pub(crate) fn tick(&self) {
        if let Some(period) = self.period {
            let mut last = self.last.lock();
            *last = (last.0 + period, Instant::now());
        }
    }

    /// In microseconds. It waits for a tick that is late.
    fn now(&self) -> u64 {
        let (time, at) = *self.last.lock();
        let passed = at.elapsed();
        microseconds(time + self.period.map_or(passed, |period| passed.min(period)))
    }
}

/// How to reach a player who is there.
#[derive(Clone)]
pub(crate) struct Link {
    pub fast: Fast,
    pub reliable: mpsc::Sender<Bytes>,
    /// Rings when the connection has to end.
    pub end: Arc<Notify>,
    /// When they came.
    pub since: Instant,
    /// How long a message takes there and back, in microseconds. Smoothed, and `None`
    /// before the first answer.
    pub distance: Arc<Mutex<Option<u32>>>,
}

/// The fast way to a player.
#[derive(Clone)]
pub(crate) enum Fast {
    /// Datagrams. What does not fit into the window pushes out the oldest.
    Datagrams(Connection),
    /// A stream, for networks without UDP. What does not fit is dropped.
    Stream(mpsc::Sender<Bytes>),
}

impl Link {
    pub(crate) fn send(&self, message: Bytes, way: Way) {
        match (way, &self.fast) {
            (Way::Fast, Fast::Datagrams(connection)) => {
                let sent = connection.send_datagram(message.clone());
                if matches!(sent, Err(SendDatagramError::TooLarge)) {
                    // Better late than never on a network with small packets.
                    self.send(message, Way::Reliable);
                }
            }
            (Way::Fast, Fast::Stream(queue)) => drop(queue.try_send(message)),
            (Way::Reliable, _) => {
                if self.reliable.try_send(message).is_err() {
                    // They do not keep up. Leaving out one would break the promise, so
                    // they connect again and get the whole state.
                    self.end.notify_one();
                }
            }
        }
    }

    /// How long they are there, in microseconds. This is the time in a question.
    pub(crate) fn age(&self) -> u64 {
        microseconds(self.since.elapsed())
    }

    /// An answer came to a question from this time. Says how far away they are now.
    fn measured(&self, asked: u64) -> Option<u32> {
        let took = u32::try_from(self.age().checked_sub(asked)?).ok()?;
        let mut distance = self.distance.lock();
        let smooth = distance.map_or(took, |before| {
            // As TCP does it: one slow answer says little.
            before - before / SMOOTH + took / SMOOTH
        });
        *distance = Some(smooth);
        Some(smooth)
    }

    fn is(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.end, &other.end)
    }
}

struct Seat {
    number: u8,
    player: UserId,
    link: Option<Link>,
}

/// The players, and the rules if they are calculated here.
pub(crate) struct Room {
    pub clock: Clock,
    seats: RwLock<Vec<Seat>>,
    game: Option<Game>,
}

/// The rules that are calculated here.
pub(crate) struct Game {
    pub inputs: Inputs,
    pub ticks_per_second: u32,
}

impl Game {
    /// Time between two ticks.
    pub(crate) fn period(&self) -> Duration {
        Duration::from_secs(1) / self.ticks_per_second.max(1)
    }
}

impl Room {
    pub(crate) fn new(game: Option<Game>) -> Self {
        Self {
            clock: Clock::new(game.as_ref().map(Game::period)),
            seats: RwLock::default(),
            game,
        }
    }

    /// Somebody is there. Another connection of theirs ends. `None` if there is no
    /// seat left.
    pub(crate) fn enter(&self, player: UserId, link: Link) -> Option<u8> {
        let mut seats = self.seats.write();
        let number = if let Some(seat) = seats.iter_mut().find(|seat| seat.player == player) {
            if let Some(old) = seat.link.replace(link) {
                old.end.notify_one();
            }
            seat.number
        } else {
            let number =
                (0..MAX_SEATS).find(|number| seats.iter().all(|seat| seat.number != *number))?;
            seats.push(Seat {
                number,
                player,
                link: Some(link),
            });
            number
        };

        announce(&seats, self.ticks_per_second());
        // Before the lock is given back: they come and go in this order for the game too.
        self.tell_game(Input::Enter {
            seat: number,
            player,
        });
        Some(number)
    }

    /// A connection ended. They keep the seat, because most come back.
    pub(crate) fn lose(&self, player: UserId, link: &Link) {
        let mut seats = self.seats.write();
        let Some(seat) = seats
            .iter_mut()
            .find(|seat| seat.player == player && seat.link.as_ref().is_some_and(|l| l.is(link)))
        else {
            return;
        };

        seat.link = None;
        let number = seat.number;
        announce(&seats, self.ticks_per_second());
        self.tell_game(Input::Leave { seat: number });
    }

    /// Somebody may not be there any more. The seat is free.
    pub(crate) fn remove(&self, player: UserId) {
        let mut seats = self.seats.write();
        let Some(index) = seats.iter().position(|seat| seat.player == player) else {
            return;
        };

        let seat = seats.swap_remove(index);
        announce(&seats, self.ticks_per_second());
        if let Some(link) = seat.link {
            link.end.notify_one();
            self.tell_game(Input::Leave { seat: seat.number });
        }
    }

    /// Hands on what the part of the game in the server says.
    pub(crate) fn tell(&self, message: &serde_json::Value) {
        self.tell_game(Input::Tell(message.to_string().into()));
    }

    /// Ends every connection.
    pub(crate) fn close(&self) {
        for seat in self.seats.write().drain(..) {
            if let Some(link) = seat.link {
                link.end.notify_one();
            }
        }
    }

    /// Hands on what a player says.
    pub(crate) fn hear(&self, seat: u8, link: &Link, message: Message, way: Way) {
        match message {
            Message::Ping(time) => {
                link.send(wire::pong(&time, self.clock.now()), way);
            }
            Message::Pong(asked) => {
                if let Some(microseconds) = link.measured(asked) {
                    self.tell_game(Input::Latency { seat, microseconds });
                }
            }
            Message::Data {
                to: To::Game,
                payload,
                ..
            } => {
                let is_taken = self.tell_game(Input::Message { seat, payload, way });
                if !is_taken && way == Way::Reliable {
                    link.end.notify_one();
                }
            }
            Message::Data {
                to: To::Everybody,
                content,
                payload,
            } => self.pass_on(
                &wire::data(From::Seat(seat), content, &payload),
                way,
                |other| other != seat,
            ),
            Message::Data {
                to: To::Seat(to),
                content,
                payload,
            } => self.pass_on(
                &wire::data(From::Seat(seat), content, &payload),
                way,
                |other| other == to,
            ),
        }
    }

    /// Sends what the rules here say to one seat, or to everybody.
    pub(crate) fn say(&self, to: Option<u8>, payload: &[u8], way: Way) {
        let message = wire::data(From::Game, Content::Bytes, payload);
        self.pass_on(&message, way, |seat| to.is_none_or(|to| to == seat));
    }

    fn pass_on(&self, message: &Bytes, way: Way, is_meant: impl Fn(u8) -> bool) {
        for seat in self.seats.read().iter() {
            if is_meant(seat.number)
                && let Some(link) = &seat.link
            {
                link.send(message.clone(), way);
            }
        }
    }

    pub(crate) fn is_anybody_there(&self) -> bool {
        self.seats.read().iter().any(|seat| seat.link.is_some())
    }

    /// Whether the game took it. One that is not here takes everything.
    fn tell_game(&self, input: Input) -> bool {
        self.game
            .as_ref()
            .is_none_or(|game| game.inputs.push(input))
    }

    fn ticks_per_second(&self) -> Option<u32> {
        self.game.as_ref().map(|game| game.ticks_per_second)
    }
}

/// Tells everybody who is there.
fn announce(seats: &[Seat], ticks_per_second: Option<u32>) {
    let players: Vec<Player> = seats
        .iter()
        .map(|seat| Player {
            seat: seat.number,
            user_id: seat.player,
            connected: seat.link.is_some(),
        })
        .collect();

    for seat in seats {
        let Some(link) = &seat.link else { continue };
        let roster = Roster {
            seat: seat.number,
            ticks_per_second,
            players: players.clone(),
        };
        match serde_json::to_vec(&roster) {
            Ok(json) => link.send(wire::roster(&json), Way::Reliable),
            Err(error) => tracing::error!(%error, "a list of players cannot be written"),
        }
    }
}
