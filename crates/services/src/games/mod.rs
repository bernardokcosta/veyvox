//! Games people play in a call.
//!
//! A game comes from its author as a package: a server part, which runs in a
//! [sandbox](veyvox_plugins), and a page that its players see. Admins of the instance
//! install it from the address of its [`manifest`], which says what the game needs and
//! where the package is. A game can have several versions at a time: an update changes
//! what new rooms run, while the rooms that are open go on with what they began with.
//!
//! - [`library`] is what is stored about games, and where they can be played.
//! - [`install`] brings versions here and takes them away.
//! - [`runtime`] starts and stops their server parts, and what is left when one crashes.
//! - [`rooms`] is what players do.
//! - [`host`] is what games can ask for, and [`progression`] what stays of them.
//!
//! What runs is behind one lock, which is never held while something is waited for, or
//! while the lock of the calls is taken.

mod archive;
mod host;
mod install;
mod library;
mod manifest;
mod progression;
mod rooms;
mod runtime;

use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};

use parking_lot::Mutex;
use tokio::sync::{Mutex as AsyncMutex, OnceCell, OwnedMutexGuard};
use veyvox_domain::ids::{ConversationId, UserId};
use veyvox_plugins::{Program, Sandbox};
use veyvox_protocol::VoiceGame;

use self::{
    rooms::Room,
    runtime::{Loaded, Version},
};
use crate::{
    limits::Limit,
    outbound::{Outbound, Reach},
};

pub use self::{
    install::{GameChange, InstallPreview, InstallRequest},
    library::{
        AvailableGame, Decisions, GameStatus, InstalledGame, Offered, PendingUpdate, SpaceGame,
    },
    manifest::{Capabilities, OptionalPermission, Permission},
    progression::{Page, Rank, Ranking},
    rooms::Query,
    rooms::{CreatedRoom, Features, RoomId},
};

/// What the operator decided about games.
#[derive(Debug, Clone)]
pub struct GameSettings {
    /// Where games are.
    pub directory: PathBuf,
    /// The module that runs games written in JavaScript, if there is one.
    pub engine: Option<PathBuf>,
    /// How much memory a game may use, in bytes.
    pub memory: usize,
    /// Where the manifest of Juno is. A new instance has it unless there is none.
    pub juno: Option<String>,
    /// Where the manifest of Jolf is. A new instance has it unless there is none.
    pub jolf: Option<String>,
    /// Whether games may come from this machine: for people who make one, and tests.
    pub from_this_machine: bool,
    /// How long a game without rooms goes on.
    pub idle: Duration,
    /// How long a game that crashed waits before it starts again. The second time it
    /// is four times as long.
    pub restart_wait: Duration,
}

/// The games of the instance.
pub struct Games {
    settings: GameSettings,
    state: Mutex<State>,
    /// One change of a game at a time.
    changes: Mutex<HashMap<String, Arc<AsyncMutex<()>>>>,
    sandbox: OnceCell<Sandbox>,
    engine: OnceCell<Program>,
    outbound: Outbound,
    creations: Limit<UserId>,
    commands: Limit<UserId>,
    connections: Limit<UserId>,
    starts: AtomicU64,
    crashes: AtomicU64,
}

#[derive(Default)]
struct State {
    games: HashMap<String, Loaded>,
    rooms: HashMap<RoomId, Room>,
}

/// How games did since the server started.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GameCounts {
    /// How often one was started.
    pub starts: u64,
    /// How often one ended by itself.
    pub crashes: u64,
    /// How many run now.
    pub running: usize,
    /// How many rooms are open now.
    pub rooms: usize,
}

impl Games {
    pub(crate) fn new(settings: GameSettings) -> Self {
        let reach = if settings.from_this_machine {
            Reach::ThisMachineToo
        } else {
            Reach::Public
        };
        Self {
            settings,
            state: Mutex::default(),
            changes: Mutex::default(),
            sandbox: OnceCell::new(),
            engine: OnceCell::new(),
            outbound: Outbound::new(reach),
            creations: Limit::new(5, 5.0 / 60.0),
            commands: Limit::new(60, 1.0),
            connections: Limit::new(10, 0.5),
            starts: AtomicU64::default(),
            crashes: AtomicU64::default(),
        }
    }

    /// How games did, for metrics.
    #[must_use]
    pub fn counts(&self) -> GameCounts {
        let state = self.state.lock();
        GameCounts {
            starts: self.starts.load(Ordering::Relaxed),
            crashes: self.crashes.load(Ordering::Relaxed),
            running: state
                .games
                .values()
                .flat_map(Loaded::versions)
                .filter(|version| version.is_running())
                .count(),
            rooms: state.rooms.len(),
        }
    }

    /// The room somebody says to have open with the name of its game, if it is there.
    pub(crate) fn shown(&self, channel_id: ConversationId, said: &VoiceGame) -> Option<VoiceGame> {
        let id = RoomId {
            channel_id,
            game_id: said.game_id.clone(),
            room_id: said.room_id.clone(),
        };
        let state = self.state.lock();
        state.rooms.get(&id)?;
        let name = state.games.get(&id.game_id)?.name.clone();
        Some(VoiceGame {
            game_id: id.game_id,
            room_id: id.room_id,
            name,
        })
    }

    /// Waits until nobody else changes this game.
    async fn change(&self, game_id: &str) -> OwnedMutexGuard<()> {
        let change = Arc::clone(self.changes.lock().entry(game_id.to_owned()).or_default());
        change.lock_owned().await
    }

    fn directory_of(&self, game_id: &str, version: &str) -> PathBuf {
        self.settings.directory.join(game_id).join(version)
    }

    fn version(&self, game_id: &str, version: &str) -> Option<Arc<Version>> {
        let state = self.state.lock();
        state.games.get(game_id)?.version(version).map(Arc::clone)
    }

    fn versions_of(&self, game_id: &str) -> Vec<Arc<Version>> {
        let state = self.state.lock();
        let game = state.games.get(game_id);
        game.into_iter()
            .flat_map(Loaded::versions)
            .map(Arc::clone)
            .collect()
    }

    fn active(&self, game_id: &str) -> Option<Arc<Version>> {
        let state = self.state.lock();
        Some(Arc::clone(&state.games.get(game_id)?.active))
    }
}
