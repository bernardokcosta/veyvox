//! Watching everything that tells what somebody does.

use std::{
    path::PathBuf,
    sync::Arc,
    time::{Duration, Instant},
};

use parking_lot::Mutex;
use reqwest::Client;
use tokio::{
    runtime::Handle,
    sync::{Notify, watch},
    task::{AbortHandle, spawn_blocking},
    time::{MissedTickBehavior, interval},
};
use veyvox_protocol::Activity;

use crate::{
    GAMES,
    board::{Board, say_the_same},
    detect::{self, Binding, Found, Program},
    dictionary::{self, Dictionary, is_program},
    icons::{self, Picture, Wanted},
    library::{Library, Places},
    media::{self, Listening, News, netease},
    now,
    presence::{self, Push, Server},
    processes::{self, Process},
    streaming,
};

/// How often it is looked which games run.
const SCAN: Duration = Duration::from_secs(15);
/// How often the lists of installed games are read again.
const LIBRARY: Duration = Duration::from_secs(60);
/// Games that tell something without a name, by their id at Discord.
const KNOWN: [(&str, &str); 1] = [("1216669957799018608", "osu!lazer")];
/// What a game is called that nothing is known about.
const UNKNOWN: &str = "Unknown game";

/// What a [`Watcher`] works with.
#[derive(Debug, Clone)]
pub struct Options {
    /// Where the newest list of games is kept.
    pub folder: PathBuf,
    /// For fetching that list.
    pub http: Client,
}

/// Finds out what somebody does until it is dropped.
///
/// It is made on the main thread and stays there, as macOS tells what plays only there.
pub struct Watcher {
    shared: Arc<Shared>,
    runtime: Handle,
    tasks: Vec<AbortHandle>,
    _players: Listening,
    _games: Server,
}

impl Watcher {
    /// Begins to watch.
    #[must_use]
    pub fn start(runtime: &Handle, options: Options) -> Self {
        let shared = Arc::new(Shared::new(Places::here()));
        let (players, netease) = watch::channel(Vec::new());
        let (pushes, shown) = watch::channel(None);

        let scan = Arc::clone(&shared).scan(options, players);
        let push = Arc::clone(&shared).follow_pushes(shown);
        let hearing = Arc::clone(&shared);
        Self {
            tasks: vec![
                runtime.spawn(scan).abort_handle(),
                runtime.spawn(push).abort_handle(),
            ],
            _players: media::listen(runtime, netease, move |news| hearing.hear(news)),
            _games: Server::start(runtime, presence::places(), pushes),
            runtime: runtime.clone(),
            shared,
        }
    }

    /// What somebody does now, the most important first. How far something that plays is,
    /// is as of when it was told: its start says how far it is by now.
    #[must_use]
    pub fn activities(&self) -> watch::Receiver<Vec<Activity>> {
        self.shared.activities.subscribe()
    }

    /// Whether `NetEase` Cloud Music plays without telling Windows what, which a person can
    /// change in its settings.
    #[must_use]
    pub fn hides_music(&self) -> watch::Receiver<bool> {
        self.shared.hides_music.subscribe()
    }

    /// Takes the games somebody named instead of those before.
    pub fn bind(&self, bindings: Vec<Binding>) {
        *self.shared.bindings.lock() = Binding::sensible(bindings).into();
        self.shared.changed.notify_one();
    }

    /// The programs that run and that a game can be tied to.
    pub async fn programs(&self) -> Vec<Program> {
        let listing = self
            .runtime
            .spawn_blocking(|| detect::programs(&processes::own()));
        listing.await.unwrap_or_default()
    }

    /// Programs for Windows that run on another system and that are no known game.
    #[must_use]
    pub fn unknown_programs(&self) -> Vec<Program> {
        self.shared.unknown.lock().clone()
    }

    /// The picture of a game, by its name: a PNG, JPEG or WebP the server takes.
    pub async fn icon(&self, name: &str) -> Picture {
        let places = self.shared.places.clone()?;
        let find = move |wanted: &Wanted| icons::find(wanted, &places);

        self.shared.icons.picture(name, find).await
    }
}

impl Drop for Watcher {
    fn drop(&mut self) {
        for task in &self.tasks {
            task.abort();
        }
    }
}

/// What the parts of a [`Watcher`] find out.
struct Shared {
    /// Nothing without a home folder.
    places: Option<Places>,
    board: Mutex<Board>,
    dictionary: Mutex<Arc<Dictionary>>,
    bindings: Mutex<Arc<[Binding]>>,
    unknown: Mutex<Vec<Program>>,
    icons: icons::Shelf,
    /// That games have other names now.
    changed: Notify,
    activities: watch::Sender<Vec<Activity>>,
    hides_music: watch::Sender<bool>,
}

impl Shared {
    fn new(places: Option<Places>) -> Self {
        Self {
            places,
            board: Mutex::default(),
            dictionary: Mutex::default(),
            bindings: Mutex::new([].into()),
            unknown: Mutex::default(),
            icons: icons::Shelf::default(),
            changed: Notify::new(),
            activities: watch::Sender::new(Vec::new()),
            hides_music: watch::Sender::new(false),
        }
    }

    /// Changes something and tells what somebody does now if that is something else.
    fn change(&self, change: impl FnOnce(&mut Board, i64)) {
        let now = now();
        let mut board = self.board.lock();
        change(&mut board, now);

        // While the board is locked, so that the last change is told last.
        let activities = board.activities(now);
        self.activities.send_if_modified(|told| {
            let is_new = !say_the_same(told, &activities);
            if is_new {
                *told = activities;
            }
            is_new
        });
    }

    fn hear(&self, news: News) {
        if news == News::PlaysHidden {
            self.hides_music.send_replace(true);
        } else {
            self.change(|board, now| board.hear(news, now));
        }
    }

    /// Looks again and again which games run.
    async fn scan(self: Arc<Self>, options: Options, players: watch::Sender<Vec<u32>>) {
        let lists = dictionary::Shelf::new(options.folder);
        let reading = lists.clone();
        let dictionary = spawn_blocking(move || reading.best(GAMES)).await;
        let dictionary = dictionary.ok().flatten().unwrap_or_default();
        let version = dictionary.version;
        *self.dictionary.lock() = dictionary.into();

        let fetching = async {
            let address = dictionary::ADDRESS;
            let newer = dictionary::sync(&options.http, address, &lists, version).await;
            if let Some(newer) = newer {
                *self.dictionary.lock() = newer.into();
                self.changed.notify_one();
            }
        };
        let looking = async {
            let library = Arc::new(Mutex::new(Installed::default()));
            let mut ticks = interval(SCAN);
            ticks.set_missed_tick_behavior(MissedTickBehavior::Delay);
            loop {
                tokio::select! {
                    _ = ticks.tick() => {}
                    () = self.changed.notified() => ticks.reset(),
                }

                let (shared, library) = (Arc::clone(&self), Arc::clone(&library));
                let look = move || {
                    let mut library = library.lock();
                    let installed = library.games(shared.places.as_ref());
                    shared.look(&processes::list(), installed)
                };
                if let Ok(netease) = spawn_blocking(look).await {
                    players.send_if_modified(|known| {
                        let is_new = *known != netease;
                        *known = netease;
                        is_new
                    });
                }
            }
        };

        tokio::join!(fetching, looking);
    }

    /// Finds the games among the processes. The processes of `NetEase` are what is left.
    fn look(&self, processes: &[Process], library: &Library) -> Vec<u32> {
        let bindings = Arc::clone(&self.bindings.lock());
        let dictionary = Arc::clone(&self.dictionary.lock());
        let games = detect::games(processes, &bindings, &dictionary, library, streaming::is_on);
        *self.unknown.lock() = detect::unknown_programs(processes, &games);
        for Found { game, process } in &games {
            self.icons.remember(Wanted {
                id: game.id.clone(),
                name: game.name.clone(),
                process: Some(with_place(process.clone())),
            });
        }
        self.change(|board, now| board.see(&games, now));

        let is_netease = |process: &&Process| {
            process
                .names()
                .any(|name| is_program(name, netease::PROGRAM))
        };
        processes
            .iter()
            .filter(is_netease)
            .map(|process| process.id)
            .collect()
    }

    /// Shows what games tell about themselves.
    async fn follow_pushes(self: Arc<Self>, mut pushes: watch::Receiver<Option<Push>>) {
        while pushes.changed().await.is_ok() {
            let push = pushes.borrow_and_update().clone();
            let shared = Arc::clone(&self);
            // It looks at a process, for which it reads files.
            let _ = spawn_blocking(move || {
                let activity = push.map(|push| shared.named(push));
                shared.change(|board, _| board.push(activity));
            })
            .await;
        }
    }

    /// Finds out what a game is called that tells something: by what it says itself, by
    /// its process or by its id.
    fn named(&self, push: Push) -> Activity {
        let process = push.process.and_then(processes::find);
        let by_process = || {
            let dictionary = Arc::clone(&self.dictionary.lock());
            Some(dictionary.game_of(process.as_ref()?)?.name.clone())
        };
        let by_id = || {
            let known = KNOWN.iter().find(|(id, _)| *id == push.client);
            known.map_or(UNKNOWN, |(_, name)| name).to_owned()
        };
        let told = push.told.name.clone();
        let name = told.or_else(by_process).unwrap_or_else(by_id);

        self.icons.remember(Wanted {
            id: String::new(),
            name: name.clone(),
            process: process.map(with_place),
        });
        push.told.called(name)
    }
}

/// A list of all processes does not say where their programs are on every system.
fn with_place(process: Process) -> Process {
    if process.program.is_some() {
        return process;
    }

    match processes::program_of(process.id) {
        Some(program) => process.with_program(program),
        None => process,
    }
}

/// The installed games, read again now and then.
#[derive(Default)]
struct Installed {
    games: Library,
    read: Option<Instant>,
}

impl Installed {
    /// Only on Linux, where games have no names of their own that a list could know. On
    /// other systems shops also have programs that run all the time and are no games.
    fn games(&mut self, places: Option<&Places>) -> &Library {
        let places = places.filter(|_| cfg!(target_os = "linux"));
        if let Some(places) = places
            && self.read.is_none_or(|read| read.elapsed() >= LIBRARY)
        {
            self.games = Library::read(places);
            self.read = Some(Instant::now());
        }

        &self.games
    }
}

#[cfg(test)]
mod tests;
