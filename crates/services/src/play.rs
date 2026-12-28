//! Lets players of a real-time game into `veyvox-play`, the program that carries what
//! they send each other.
//!
//! Who may play is decided by the caller. Here is only which arena belongs to which
//! room and who is in it. A player is in one arena at a time, like in one call.

use std::collections::HashMap;

use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use parking_lot::Mutex;
use serde::Serialize;
use serde_json::{Value, json};
use tokio::sync::mpsc;
use url::Url;
use veyvox_domain::ids::UserId;
use veyvox_protocol::{
    ErrorCode,
    play::{Arena, FromPlay, Simulation, ToPlay},
};

use crate::{App, Failure, Result, games::RoomId};

/// Where a client brings its ticket if its network lets no UDP through.
const RELAY: &str = "/api/play";

/// What the rules of a room may have said before the game listened to any of it.
const MAX_UNHEARD: usize = 256;

/// What a client needs to play.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Admission {
    /// Where to connect with WebTransport. The ticket is in it.
    pub url: String,
    /// The SHA-256 of the certificate it has there, in base64.
    pub certificate: String,
    /// The other way in, a WebSocket of this server. The ticket is the first message.
    pub relay: &'static str,
    /// Good for one connection, whichever way.
    pub ticket: String,
    /// Who tells the client its address, for finding a direct way to other players. Only
    /// if the game may do that.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stun: Option<String>,
}

/// The rooms that are played, and the way to `veyvox-play`.
#[derive(Default)]
pub struct Play(Mutex<State>);

#[derive(Default)]
struct State {
    program: Option<Program>,
    /// Never goes back, so that nothing late reaches the wrong arena.
    last: Arena,
    arenas: HashMap<RoomId, Open>,
    players: HashMap<UserId, Arena>,
}

/// A room that is played.
struct Open {
    arena: Arena,
    /// What its rules say, for the game in the server. Told in order, by one task.
    said: mpsc::Sender<Value>,
}

/// The way to `veyvox-play` while it runs.
pub struct Program {
    /// Takes what it is told.
    pub orders: mpsc::Sender<ToPlay>,
    /// The UDP port for players.
    pub port: u16,
    /// The port on this computer for players without UDP.
    pub relay_port: u16,
    /// The UDP port that tells players their address.
    pub stun_port: Option<u16>,
    /// The SHA-256 of its certificate, in base64.
    pub certificate: String,
}

impl State {
    fn tell(&self, order: ToPlay) {
        if let Some(program) = &self.program
            && program.orders.try_send(order).is_err()
        {
            tracing::error!("the game program does not get to what it is told");
        }
    }

    fn take_out(&mut self, player: UserId) {
        if let Some(arena) = self.players.remove(&player) {
            self.tell(ToPlay::Remove { arena, player });
        }
    }

    fn close(&mut self, room: &RoomId) {
        if let Some(Open { arena, .. }) = self.arenas.remove(room) {
            self.players.retain(|_, there| *there != arena);
            self.tell(ToPlay::Close { arena });
        }
    }

    fn room_of(&self, arena: Arena) -> Option<RoomId> {
        self.arenas
            .iter()
            .find_map(|(room, open)| (open.arena == arena).then(|| room.clone()))
    }
}

impl App {
    /// The program is ready, for the first time or again. It knows nothing of what was.
    pub fn play_started(&self, program: Program) {
        let mut state = self.play.0.lock();
        state.arenas.clear();
        state.players.clear();
        state.program = Some(program);
    }

    /// The program ended. Players ask to come in again once it is back.
    pub fn play_stopped(&self) {
        self.play.0.lock().program = None;
    }

    /// Takes in what the program says, and hands on what is for a game.
    pub fn heard_from_play(&self, news: FromPlay) {
        let mut state = self.play.0.lock();
        let (arena, message, is_over) = match news {
            FromPlay::Started { .. } => return,
            FromPlay::Certificate { certificate } => {
                if let Some(program) = &mut state.program {
                    program.certificate = certificate;
                }
                return;
            }
            FromPlay::Said { arena, message } => (arena, message, false),
            FromPlay::Failed { arena, reason } => {
                tracing::warn!(arena, reason, "the rules of a game broke");
                (arena, json!({ "failed": reason }), true)
            }
        };
        // It may just have been closed.
        let Some(room) = state.room_of(arena) else {
            return;
        };

        let is_heard = state
            .arenas
            .get(&room)
            .is_some_and(|open| open.said.try_send(message).is_ok());
        if !is_heard {
            tracing::error!(
                game = room.game_id,
                "a game does not get to what its rules say, so the room begins again"
            );
        }
        if is_over || !is_heard {
            // The next player opens it anew.
            state.close(&room);
        }
    }

    /// The arena of a room, which is opened if it is not.
    fn arena_of(
        &self,
        state: &mut State,
        room: &RoomId,
        simulation: impl FnOnce() -> Option<Simulation>,
    ) -> Arena {
        if let Some(open) = state.arenas.get(room) {
            return open.arena;
        }

        state.last += 1;
        let arena = state.last;
        let (said, mut waiting) = mpsc::channel(MAX_UNHEARD);
        state.arenas.insert(room.clone(), Open { arena, said });
        state.tell(ToPlay::Open {
            arena,
            simulation: simulation(),
        });

        let (parts, room) = (self.downgrade(), room.clone());
        self.runtime.spawn(async move {
            // Ends with the arena.
            while let Some(message) = waiting.recv().await {
                let Some(app) = parts.upgrade().map(Self::from) else {
                    return;
                };
                app.tell_game(&room, message).await;
            }
        });
        arena
    }

    /// Lets somebody into the arena of a room, and out of any other. The first one opens
    /// it, with the rules that `simulation` gives if they are calculated there. With
    /// `is_direct`, players may also find a way to each other without this server.
    ///
    /// # Errors
    ///
    /// Refuses with `game_channel_unavailable` while the program does not run.
    pub fn enter_arena(
        &self,
        player: UserId,
        room: &RoomId,
        is_direct: bool,
        simulation: impl FnOnce() -> Option<Simulation>,
    ) -> Result<Admission> {
        let mut state = self.play.0.lock();
        let Some(program) = &state.program else {
            return Err(ErrorCode::GameChannelUnavailable.into());
        };
        let (host, port) = self.play_host(program.port)?;
        let stun = program
            .stun_port
            .filter(|_| is_direct)
            .map(|port| format!("stun:{host}:{port}"));
        let certificate = program.certificate.clone();

        let arena = self.arena_of(&mut state, room, simulation);
        if state
            .players
            .get(&player)
            .is_some_and(|there| *there != arena)
        {
            state.take_out(player);
        }
        state.players.insert(player, arena);

        let ticket = URL_SAFE_NO_PAD.encode(rand::random::<[u8; 24]>());
        state.tell(ToPlay::Admit {
            arena,
            ticket: ticket.clone(),
            player,
        });
        Ok(Admission {
            url: format!("https://{host}:{port}/{ticket}"),
            certificate,
            relay: RELAY,
            ticket,
            stun,
        })
    }

    /// Somebody does not play any more: they left the room of the game or the call.
    pub fn leave_arena(&self, player: UserId) {
        self.play.0.lock().take_out(player);
    }

    /// Somebody shows now which room they have open, or none: they play in no other.
    pub(crate) fn stay_in_arena(&self, player: UserId, room: Option<&RoomId>) {
        let mut state = self.play.0.lock();
        let shown = room.and_then(|room| state.arenas.get(room));
        if state.players.get(&player).copied() != shown.map(|open| open.arena) {
            state.take_out(player);
        }
    }

    /// A room is over.
    pub fn close_arena(&self, room: &RoomId) {
        self.play.0.lock().close(room);
    }

    /// Hands on what a game says to its rules there. They begin with it if nobody
    /// played yet.
    pub fn tell_arena(
        &self,
        room: &RoomId,
        message: Value,
        simulation: impl FnOnce() -> Option<Simulation>,
    ) {
        let mut state = self.play.0.lock();
        if state.program.is_some() {
            let arena = self.arena_of(&mut state, room, simulation);
            state.tell(ToPlay::Tell { arena, message });
        }
    }

    /// The port on this computer that takes players without UDP.
    #[must_use]
    pub fn play_relay_port(&self) -> Option<u16> {
        Some(self.play.0.lock().program.as_ref()?.relay_port)
    }

    /// Where players reach the program: what the operator says, or the host of this
    /// instance, and the port it says itself.
    fn play_host(&self, port: u16) -> Result<(String, u16)> {
        if let Some(host) = &self.settings.game_host {
            let split = host.rsplit_once(':').and_then(|(host, port)| {
                let is_whole = !host.contains(':') || host.ends_with(']');
                Some((host.to_owned(), port.parse().ok().filter(|_| is_whole)?))
            });
            return Ok(split.unwrap_or_else(|| (host.clone(), port)));
        }

        let origin = Url::parse(&self.settings.public_origin)
            .map_err(|error| Failure::Broken(error.to_string()))?;
        let host = origin.host_str().ok_or(ErrorCode::GameChannelUnavailable)?;
        Ok((host.to_owned(), port))
    }
}
