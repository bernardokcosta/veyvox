//! Which rooms there are and who may enter them.

use std::{
    collections::HashMap,
    sync::Arc,
    time::{Duration, Instant},
};

use parking_lot::Mutex;
use tokio::sync::mpsc;
use veyvox_domain::ids::UserId;
use veyvox_protocol::play::{Arena, FromPlay, ToPlay};

use crate::{room::Room, simulation::Simulations};

/// How long a ticket is good for.
const TICKET_LASTS: Duration = Duration::from_secs(30);

/// The rooms of this server.
pub(crate) struct Rooms {
    simulations: Simulations,
    events: mpsc::Sender<FromPlay>,
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    rooms: HashMap<Arena, Arc<Room>>,
    tickets: HashMap<String, Ticket>,
}

struct Ticket {
    arena: Arena,
    player: UserId,
    until: Instant,
}

impl Rooms {
    pub(crate) fn new(simulations: Simulations, events: mpsc::Sender<FromPlay>) -> Self {
        Self {
            simulations,
            events,
            state: Mutex::default(),
        }
    }

    /// Does what the server says.
    pub(crate) fn obey(&self, order: ToPlay) {
        let mut state = self.state.lock();
        match order {
            ToPlay::Open { arena, simulation } => {
                let room = match simulation {
                    None => Arc::new(Room::new(None)),
                    Some(simulation) => {
                        self.simulations
                            .start(arena, simulation, self.events.clone())
                    }
                };
                if let Some(old) = state.rooms.insert(arena, room) {
                    old.close();
                }
            }
            ToPlay::Admit {
                arena,
                ticket,
                player,
            } => {
                let now = Instant::now();
                state.tickets.retain(|_, ticket| ticket.until > now);
                state.tickets.insert(
                    ticket,
                    Ticket {
                        arena,
                        player,
                        until: now + TICKET_LASTS,
                    },
                );
            }
            ToPlay::Remove { arena, player } => {
                state
                    .tickets
                    .retain(|_, ticket| (ticket.arena, ticket.player) != (arena, player));
                if let Some(room) = state.rooms.get(&arena) {
                    room.remove(player);
                }
            }
            ToPlay::Tell { arena, message } => {
                if let Some(room) = state.rooms.get(&arena) {
                    room.tell(&message);
                }
            }
            ToPlay::Close { arena } => {
                state.tickets.retain(|_, ticket| ticket.arena != arena);
                if let Some(room) = state.rooms.remove(&arena) {
                    room.close();
                }
            }
        }
    }

    /// Takes a ticket. It is good only once.
    pub(crate) fn redeem(&self, ticket: &str) -> Option<(Arc<Room>, UserId)> {
        let mut state = self.state.lock();
        let ticket = state.tickets.remove(ticket)?;
        if ticket.until <= Instant::now() {
            return None;
        }
        Some((state.rooms.get(&ticket.arena)?.clone(), ticket.player))
    }
}
