//! Where the players of one game meet.

use std::{sync::Arc, time::Instant};

use bytes::Bytes;
use parking_lot::RwLock;
use tokio::sync::{Notify, mpsc};
use veyvox_domain::ids::UserId;
use veyvox_protocol::play::{Player, Roster, TICKS_PER_SECOND};
use wtransport::{Connection, error::SendDatagramError};

use crate::{
    simulation::{Input, Inputs},
    wire::{self, Content, From, MAX_SEATS, Message, To, Way},
};

/// How to reach a player who is there.
#[derive(Clone)]
pub(crate) struct Link {
    pub fast: Fast,
    pub reliable: mpsc::Sender<Bytes>,
    /// Rings when the connection has to end.
    pub end: Arc<Notify>,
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
    opened: Instant,
    seats: RwLock<Vec<Seat>>,
    game: Option<Inputs>,
}

impl Room {
    pub(crate) fn new(game: Option<Inputs>) -> Self {
        Self {
            opened: Instant::now(),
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
                let now = u64::try_from(self.opened.elapsed().as_micros()).unwrap_or(u64::MAX);
                link.send(wire::pong(&time, now), way);
            }
            // Nobody is behind that seat to connect to.
            Message::Data {
                to: To::Game,
                content: Content::Signal,
                ..
            } => {}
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
        self.game.as_ref().is_none_or(|game| game.push(input))
    }

    fn ticks_per_second(&self) -> Option<u32> {
        self.game.as_ref().map(|_| TICKS_PER_SECOND)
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
