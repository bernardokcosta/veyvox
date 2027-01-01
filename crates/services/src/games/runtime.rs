//! The server parts of games: which versions there are, and which of them run.
//!
//! A version starts with its first room and stops a while after its last one. If it
//! ends by itself its rooms are gone, and it can start again a moment later. One that
//! keeps doing that is stopped for good, until an admin looks at it.

use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
    sync::{Arc, atomic::Ordering},
    time::{Duration, Instant},
};

use futures_util::future::join_all;
use parking_lot::Mutex;
use serde::Deserialize;
use serde_json::json;
use tokio::{fs, sync::Mutex as AsyncMutex, task};
use veyvox_plugins::{CallError, Instance, Limits, Program, Sandbox};
use veyvox_protocol::{ErrorCode, ServerEvent, games::Permission};

use super::{
    Games, archive,
    host::GameHost,
    manifest::{ServerPart, parts_of},
    rooms::RoomId,
};
use crate::{App, Failure, Result, clock, hub::Audience};

/// How often a game may crash within a while.
const MAX_CRASHES: usize = 3;
const CRASH_WINDOW: Duration = Duration::from_mins(10);
const LONGER_EACH_TIME: u32 = 4;
/// How long a game may think in a tick. Games that play against people think then, and
/// everybody else waits meanwhile anyway.
const TICK: Duration = Duration::from_secs(30);
/// What was compiled for games in JavaScript, and for a version.
const COMPILED_ENGINE: &str = ".engine";
const COMPILED: &str = ".compiled";

/// A game with its versions.
pub(super) struct Loaded {
    pub name: String,
    /// Whether an admin switched it off.
    pub is_off: bool,
    /// What new rooms run.
    pub active: Arc<Version>,
    /// What a rollback returns to.
    pub previous: Option<Arc<Version>>,
    /// Versions that are here only for rooms that are still open.
    pub leaving: Vec<Arc<Version>>,
}

impl Loaded {
    pub fn versions(&self) -> impl Iterator<Item = &Arc<Version>> {
        [&self.active]
            .into_iter()
            .chain(&self.previous)
            .chain(&self.leaving)
    }

    pub fn version(&self, version: &str) -> Option<&Arc<Version>> {
        self.versions().find(|one| one.number == version)
    }

    /// Makes `next` the one that new rooms run. Of the others `previous` is kept for a
    /// rollback. Returns the version whose place `next` takes, if there was one with
    /// the same name.
    pub fn activate(&mut self, next: Arc<Version>, previous: Option<&str>) -> Option<Arc<Version>> {
        let versions: Vec<_> = self.versions().map(Arc::clone).collect();
        self.active = next;
        self.previous = None;
        self.leaving.clear();

        let mut replaced = None;
        for version in versions {
            if Arc::ptr_eq(&version, &self.active) {
                continue;
            }
            if version.number == self.active.number {
                replaced = Some(version);
            } else if previous == Some(version.number.as_str()) {
                self.previous = Some(version);
            } else {
                self.leaving.push(version);
            }
        }
        replaced
    }
}

/// Files of a version.
#[derive(Debug, Clone)]
pub(super) struct Files {
    pub server: String,
    pub icon: Option<String>,
    pub cover: Option<String>,
    /// The rules of a real-time game that are calculated on the server.
    pub simulation: Option<String>,
}

/// A version that is on the disk. It runs only while there is an instance.
pub(super) struct Version {
    pub game_id: String,
    pub number: String,
    pub directory: PathBuf,
    pub files: Files,
    pub permissions: BTreeSet<Permission>,
    run: Mutex<Run>,
    /// Held by whoever starts it.
    starting: AsyncMutex<()>,
}

#[derive(Default)]
struct Run {
    instance: Option<Arc<Instance>>,
    /// How much is going on that needs it to stay.
    busy: usize,
    is_ticking: bool,
    idle_since: Option<Instant>,
    crashes: Vec<Instant>,
    starts_after: Option<Instant>,
    /// Whether it is not one of the versions any more.
    is_gone: bool,
}

/// Something is going on in a version, so it is not stopped for having no rooms.
pub(super) struct Busy<'a>(&'a Version);

impl Drop for Busy<'_> {
    fn drop(&mut self) {
        self.0.run.lock().busy -= 1;
    }
}

impl Version {
    pub fn new(
        game_id: String,
        number: String,
        directory: PathBuf,
        files: Files,
        permissions: BTreeSet<Permission>,
    ) -> Arc<Self> {
        Arc::new(Self {
            game_id,
            number,
            directory,
            files,
            permissions,
            run: Mutex::default(),
            starting: AsyncMutex::default(),
        })
    }

    /// A file of it, if the path stays within `root`.
    pub fn file(&self, root: Option<&str>, path: &str) -> Option<PathBuf> {
        let mut file = self.directory.clone();
        file.extend(root);
        file.extend(parts_of(path)?);
        Some(file)
    }

    pub fn is_running(&self) -> bool {
        self.run.lock().instance.is_some()
    }

    pub fn is_run_by(&self, instance: &Arc<Instance>) -> bool {
        let run = self.run.lock();
        run.instance
            .as_ref()
            .is_some_and(|running| Arc::ptr_eq(running, instance))
    }

    pub fn instance(&self) -> Option<Arc<Instance>> {
        self.run.lock().instance.clone()
    }

    pub fn busy(&self) -> Busy<'_> {
        self.run.lock().busy += 1;
        Busy(self)
    }

    /// Forgets that it crashed.
    pub fn forgive(&self) {
        let mut run = self.run.lock();
        run.crashes.clear();
        run.starts_after = None;
    }

    /// Writes down that it crashed, and returns how often it did lately.
    fn crash(&self, wait: Duration) -> usize {
        let now = Instant::now();
        let mut run = self.run.lock();
        run.crashes.retain(|at| now - *at < CRASH_WINDOW);
        let factor = u32::try_from(run.crashes.len())
            .ok()
            .and_then(|before| LONGER_EACH_TIME.checked_pow(before))
            .unwrap_or(u32::MAX);
        run.crashes.push(now);
        run.starts_after = Some(now + wait.saturating_mul(factor));
        run.crashes.len()
    }
}

impl Games {
    async fn sandbox(&self) -> Result<&Sandbox, String> {
        self.sandbox
            .get_or_try_init(async || Sandbox::new().map_err(|error| error.to_string()))
            .await
    }

    /// What runs games in JavaScript. Compiled at most once.
    async fn engine(&self, app: &App) -> Result<Program, String> {
        let engine =
            self.engine
                .get_or_try_init(async || {
                    let path = self.settings.engine.clone().ok_or(
                        "this server has no engine for games in JavaScript (see GAME_ENGINE)",
                    )?;
                    app.compile(&path, self.settings.directory.join(COMPILED_ENGINE))
                        .await
                        .map_err(|error| format!("the engine for games: {error}"))
                })
                .await?;
        Ok(engine.clone())
    }

    fn all_versions(&self) -> Vec<Arc<Version>> {
        let state = self.state.lock();
        state
            .games
            .values()
            .flat_map(Loaded::versions)
            .map(Arc::clone)
            .collect()
    }

    fn rooms_of(&self, version: &Arc<Version>) -> Vec<RoomId> {
        let state = self.state.lock();
        state
            .rooms
            .iter()
            .filter(|(_, room)| Arc::ptr_eq(&room.version, version))
            .map(|(id, _)| id.clone())
            .collect()
    }
}

impl App {
    async fn compile(&self, module: &Path, cache: PathBuf) -> Result<Program, String> {
        let module = fs::read(module).await.map_err(|error| error.to_string())?;
        self.games.sandbox().await?;
        let app = self.clone();
        task::spawn_blocking(move || {
            let sandbox = app.games.sandbox.get().ok_or("there is no sandbox")?;
            sandbox
                .compile(&module, Some(&cache))
                .map_err(|error| error.to_string())
        })
        .await
        .map_err(|error| error.to_string())?
    }

    /// Compiles what games in JavaScript run in, if one is installed. After an update that
    /// takes seconds, for which the first who opens a room would have to wait.
    pub async fn prepare_games(&self) {
        let is_wanted = {
            let state = self.games.state.lock();
            state.games.values().any(|game| {
                let entry = &game.active.files.server;
                !game.is_off && matches!(ServerPart::of(entry), Some(ServerPart::Script))
            })
        };
        if is_wanted && let Err(reason) = self.games.engine(self).await {
            tracing::error!(reason, "games in JavaScript cannot be played");
        }
    }

    /// Starts a version. The error is a text for admins.
    pub(super) async fn launch_game(&self, version: &Arc<Version>) -> Result<Instance, String> {
        self.games.starts.fetch_add(1, Ordering::Relaxed);
        let entry = &version.files.server;
        let file = version
            .file(None, entry)
            .ok_or_else(|| format!("{entry} is no path within the package"))?;
        let program = match ServerPart::of(entry) {
            Some(ServerPart::Module) => {
                self.compile(&file, version.directory.join(COMPILED))
                    .await?
            }
            Some(ServerPart::Script) => {
                let script = fs::read_to_string(&file)
                    .await
                    .map_err(|error| format!("{entry}: {error}"))?;
                self.games.engine(self).await?.with_script(script)
            }
            None => {
                return Err(format!(
                    "{entry} is neither a script (.mjs) nor a module (.wasm)"
                ));
            }
        };

        let about = json!({ "gameId": version.game_id, "version": version.number });
        Instance::start(
            self.games.sandbox().await?,
            program,
            Arc::new(GameHost::new(self, version)),
            Limits::with_memory(self.games.settings.memory),
            &about,
        )
        .await
        .map_err(|error| error.to_string())
    }

    /// The instance of a version, which is started if it does not run.
    ///
    /// # Errors
    ///
    /// Refuses with `game_not_found` or `game_disabled` if it must not run any more, and
    /// with `game_crashed` if it cannot.
    pub(super) async fn run_game(&self, version: &Arc<Version>) -> Result<Arc<Instance>> {
        let _one_at_a_time = version.starting.lock().await;
        match self.games.state.lock().games.get(&version.game_id) {
            None => return Err(ErrorCode::GameNotFound.into()),
            Some(game) if game.is_off => return Err(ErrorCode::GameDisabled.into()),
            Some(_) => {}
        }
        {
            let run = version.run.lock();
            if let Some(instance) = &run.instance {
                return Ok(Arc::clone(instance));
            }
            if run.is_gone || run.starts_after.is_some_and(|at| Instant::now() < at) {
                return Err(ErrorCode::GameCrashed.into());
            }
        }

        let instance = match self.launch_game(version).await {
            Ok(instance) => Arc::new(instance),
            Err(reason) => {
                self.after_crash(version, &reason).await;
                return Err(ErrorCode::GameCrashed.into());
            }
        };
        let is_gone = {
            let mut run = version.run.lock();
            if !run.is_gone {
                run.instance = Some(Arc::clone(&instance));
                run.idle_since = None;
            }
            run.is_gone
        };
        if is_gone {
            instance.stop().await;
            return Err(ErrorCode::GameCrashed.into());
        }
        self.watch_game(Arc::clone(version), &instance);
        Ok(instance)
    }

    /// Notices when an instance ends by itself.
    fn watch_game(&self, version: Arc<Version>, instance: &Arc<Instance>) {
        let ended = instance.ended();
        let instance = Arc::downgrade(instance);
        // It must not keep the server from ending.
        let parts = self.downgrade();

        self.runtime.spawn(async move {
            let ending = ended.await;
            let Some(app) = parts.upgrade().map(Self::from) else {
                return;
            };
            let was_running = version
                .run
                .lock()
                .instance
                .take_if(|running| Arc::downgrade(running).ptr_eq(&instance))
                .is_some();
            // Otherwise it was stopped.
            if was_running {
                app.after_crash(&version, &ending.to_string()).await;
            }
        });
    }

    /// A version ended by itself: its rooms are gone, and it cannot come back at once.
    async fn after_crash(&self, version: &Arc<Version>, reason: &str) {
        if version.run.lock().is_gone {
            return;
        }
        self.games.crashes.fetch_add(1, Ordering::Relaxed);
        let crashes = version.crash(self.games.settings.restart_wait);
        let game_id = version.game_id.clone();
        tracing::error!(
            game = game_id,
            version = version.number,
            reason,
            "a game crashed"
        );
        self.drop_rooms(version);

        let is_active = self
            .games
            .active(&game_id)
            .is_some_and(|active| Arc::ptr_eq(&active, version));
        if crashes < MAX_CRASHES || !is_active {
            return;
        }
        let minutes = CRASH_WINDOW.as_secs() / 60;
        let error = format!("Stopped after {MAX_CRASHES} crashes in {minutes} minutes: {reason}");
        let stored = self
            .store
            .write(move |write| {
                write.execute(
                    "UPDATE installed_games SET status = 'error', last_error = ?2, updated_at = ?3 WHERE id = ?1",
                    (game_id, error, clock::now()),
                )?;
                Ok::<_, Failure>(())
            })
            .await;
        let told = match stored {
            Ok(()) => self.tell_games_changed().await,
            Err(error) => Err(error),
        };
        if let Err(error) = told {
            tracing::error!(%error, "that a game keeps crashing could not be stored");
        }
    }

    /// Ends the rooms of a version, and tells their channels.
    fn drop_rooms(&self, version: &Arc<Version>) {
        for id in self.games.rooms_of(version) {
            if self.forget_room(&id) {
                self.tell_room_changed(&id, Some(true));
            }
        }
    }

    /// A room is over. Every way in which one ends goes through here.
    fn forget_room(&self, id: &RoomId) -> bool {
        let was_open = self.games.state.lock().rooms.remove(id).is_some();
        if was_open {
            self.close_voice_game(id.channel_id, &id.game_id, &id.room_id);
            self.close_arena(id);
        }
        was_open
    }

    pub(super) fn tell_room_changed(&self, id: &RoomId, room_list_changed: Option<bool>) {
        self.hub.publish(
            &Audience::Channel(id.channel_id),
            &ServerEvent::GameUpdated {
                channel_id: id.channel_id,
                game_id: id.game_id.clone(),
                room_id: id.room_id.clone(),
                room_list_changed,
            },
        );
    }

    /// Stops a version and ends its rooms. One that is `gone` does not come back.
    pub(super) async fn stop_game(&self, version: &Arc<Version>, gone: bool) {
        version.run.lock().is_gone |= gone;
        // Whoever starts it right now is done after this.
        let starting = version.starting.lock().await;
        let instance = {
            let mut run = version.run.lock();
            run.idle_since = None;
            run.instance.take()
        };
        drop(starting);

        self.drop_rooms(version);
        if let Some(instance) = instance {
            instance.stop().await;
        }
    }

    /// Gives every game that runs its second of time, and stops what nobody needs.
    /// Returns when all are done. A game that still works on the last one is left out.
    pub async fn tick_games(&self) {
        let versions = self.games.all_versions();
        join_all(versions.iter().map(async |version| {
            if std::mem::replace(&mut version.run.lock().is_ticking, true) {
                return;
            }
            self.look_at_version(version, true).await;
            version.run.lock().is_ticking = false;
        }))
        .await;
    }

    /// Stops what nobody needs of a game.
    pub(super) async fn look_at_game(&self, game_id: &str) {
        let versions = self.games.versions_of(game_id);
        join_all(
            versions
                .iter()
                .map(|version| self.look_at_version(version, false)),
        )
        .await;
    }

    async fn look_at_version(&self, version: &Arc<Version>, with_tick: bool) {
        // What the game says itself, if it says something.
        let mut in_use = None;
        if let Some(instance) = version.instance() {
            if with_tick && !tick(version, &instance).await {
                return;
            }
            for id in self.closed_rooms(version, &instance).await {
                self.forget_room(&id);
            }
            in_use = match instance.call("hasActiveRooms", ()).await {
                Ok(answer) => serde_json::from_str::<Option<bool>>(answer.get())
                    .ok()
                    .flatten(),
                Err(CallError::Thrown(_)) => None,
                Err(CallError::Ended(_)) => return,
            };
        }

        let Some(unneeded) = self.unneeded(version, in_use) else {
            return;
        };
        if !unneeded.is_active {
            self.drop_rooms(version);
        }
        if let Some(instance) = unneeded.instance {
            instance.stop().await;
        }
        if unneeded.is_gone {
            self.remove_files_later(version);
        }
    }

    /// The rooms of a version that the game does not have any more. Those of a channel
    /// for which it has no answer stay.
    async fn closed_rooms(&self, version: &Arc<Version>, instance: &Instance) -> Vec<RoomId> {
        // Rooms that are opened from here on are not in the answers.
        let known = self.games.rooms_of(version);
        let channels: BTreeSet<_> = known.iter().map(|id| id.channel_id).collect();
        let mut closed = Vec::new();
        for channel_id in channels {
            if let Ok(answer) = instance.call("listRooms", (channel_id,)).await
                && let Ok(open) = serde_json::from_str::<Vec<Listed>>(answer.get())
            {
                let is_closed = |id: &&RoomId| {
                    id.channel_id == channel_id
                        && open.iter().all(|room| room.room_id != id.room_id)
                };
                closed.extend(known.iter().filter(is_closed).cloned());
            }
        }
        closed
    }

    /// Whether nobody needs a version. It does not run any more after this, and one that
    /// was here only for its rooms is not one of the versions any more.
    fn unneeded(&self, version: &Arc<Version>, says: Option<bool>) -> Option<Unneeded> {
        let mut state = self.games.state.lock();
        let has_rooms = state
            .rooms
            .values()
            .any(|room| Arc::ptr_eq(&room.version, version));
        let game = state.games.get_mut(&version.game_id)?;
        let is_active = Arc::ptr_eq(&game.active, version);
        let is_previous = game
            .previous
            .as_ref()
            .is_some_and(|previous| Arc::ptr_eq(previous, version));

        let mut run = version.run.lock();
        // An old version follows its own answer. The active one stays while there is
        // anything that speaks for it.
        let in_use = says.map_or(has_rooms, |says| says || (is_active && has_rooms));
        if in_use || run.busy > 0 {
            run.idle_since = None;
            return None;
        }

        if is_active || is_previous {
            // The previous one stays on the disk for a rollback, but need not run.
            run.instance.as_ref()?;
            let since = *run.idle_since.get_or_insert_with(Instant::now);
            if is_active && since.elapsed() < self.games.settings.idle {
                return None;
            }
            run.idle_since = None;
        } else {
            let place = game
                .leaving
                .iter()
                .position(|leaving| Arc::ptr_eq(leaving, version))?;
            game.leaving.remove(place);
            run.is_gone = true;
        }
        Some(Unneeded {
            instance: run.instance.take(),
            is_active,
            is_gone: run.is_gone,
        })
    }

    /// Removes the files of a version, unless the same version was installed again.
    pub(super) fn remove_files_later(&self, version: &Version) {
        let (game_id, version) = (version.game_id.clone(), version.number.clone());
        let app = self.clone();
        self.runtime.spawn(async move {
            let _change = app.games.change(&game_id).await;
            let is_back = {
                let state = app.games.state.lock();
                state
                    .games
                    .get(&game_id)
                    .is_some_and(|game| game.version(&version).is_some())
            };
            if !is_back {
                let directory = app.games.directory_of(&game_id, &version);
                let removed = task::spawn_blocking(move || archive::remove(&directory)).await;
                if !matches!(removed, Ok(Ok(()))) {
                    tracing::warn!(
                        game = game_id,
                        version,
                        "the files of a version are still there"
                    );
                }
            }
        });
    }

    /// Stops every game, because the server ends.
    pub async fn stop_games(&self) {
        let versions = self.games.all_versions();
        {
            let mut state = self.games.state.lock();
            state.games.clear();
            state.rooms.clear();
        }
        join_all(versions.iter().map(|version| self.stop_game(version, true))).await;
    }
}

/// A version that nobody needs, and that does not run any more.
struct Unneeded {
    /// What is left to stop.
    instance: Option<Arc<Instance>>,
    is_active: bool,
    /// Whether it is not one of the versions any more.
    is_gone: bool,
}

#[derive(Deserialize)]
struct Listed {
    #[serde(rename = "roomId")]
    room_id: String,
}

/// Lets a game go on by itself. Returns whether it still runs.
async fn tick(version: &Version, instance: &Instance) -> bool {
    match instance.call_within(TICK, "tick", ()).await {
        Ok(_) => true,
        Err(CallError::Thrown(error)) => {
            tracing::error!(
                game = version.game_id,
                version = version.number,
                error = error.message,
                "a game failed by itself"
            );
            true
        }
        Err(CallError::Ended(_)) => false,
    }
}
