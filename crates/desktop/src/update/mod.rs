//! Finds new versions of the app, loads them, and installs them.
//!
//! [`way`] says who installs them, [`machine`] what happens after what, [`source`] is the
//! only part with a network, [`store`] the folder for them, and [`install`] what replaces
//! the app. See `docs/systems/clients.md`.

mod engine;
mod install;
mod machine;
mod source;
mod store;
#[cfg(test)]
pub(crate) mod testing;
mod trouble;
mod way;

use std::{
    path::{Path, PathBuf},
    pin::Pin,
    sync::Arc,
    time::Duration,
};

use parking_lot::Mutex;
use reqwest::Url;
use tokio::{
    sync::{mpsc, watch},
    task::{JoinHandle, spawn_blocking},
    time::{Instant, sleep_until},
};
use veyvox_ui::{UpdateState, UpdateWay};
use veyvox_update::{Arch, Key, Package, System, Version};

pub(crate) use self::{engine::EngineSource, trouble::Trouble};
use self::{
    install::{After, install},
    machine::{Machine, News, Task},
    source::{Release, Source},
    store::Store,
    way::{Offer, Place, Traces},
};

/// Its folder among the things of the app.
const FOLDER: &str = "update";
/// The start has more important things to load.
const FIRST: Duration = Duration::from_secs(10);
/// How long it is said that there is nothing new.
const SAID: Duration = Duration::from_secs(5);
/// Nobody clicks more often in between.
const WISHES: usize = 4;
/// Who makes the releases, given when the app is built. An app without it installs nothing.
const KEY: Option<&str> = option_env!("VEYVOX_UPDATE_KEY");
/// Where to look instead, and whose signature counts there. Only in builds for work on the
/// app: whoever could set it could else put another app here.
#[cfg(debug_assertions)]
const OTHER_ADDRESS: &str = "VEYVOX_UPDATE_ADDRESS";
#[cfg(debug_assertions)]
const OTHER_KEY: &str = "VEYVOX_UPDATE_KEY";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Wish {
    Look,
    Install,
}

/// What this app knows about newer versions of itself.
pub(crate) struct Updater {
    way: Option<UpdateWay>,
    state: watch::Sender<UpdateState>,
    wishes: mpsc::Sender<Wish>,
    shared: Arc<Mutex<Shared>>,
    driver: Mutex<Option<Driver>>,
    task: Mutex<Option<JoinHandle<()>>>,
}

/// What the end of the app needs to know.
#[derive(Default)]
struct Shared {
    /// What can be installed, and how.
    ready: Option<(Place, Store, Package)>,
    /// What to start once this app has ended.
    next: Option<PathBuf>,
    /// The last thing that went wrong.
    trouble: Option<String>,
}

impl Updater {
    /// Nothing happens before [`Self::begin`].
    pub(crate) fn new(folder: &Path) -> Self {
        let key = trusted();
        let traces = Traces::here();
        let place = System::here().and_then(|system| Place::find(system, &traces));
        let settings = Settings {
            address: address(),
            // A copy that is being worked on asks nobody by itself.
            looks_by_itself: !cfg!(debug_assertions) || is_elsewhere(),
            way: way::way(&traces, place.as_ref(), key.is_some()),
            own: env!("CARGO_PKG_VERSION").parse().ok(),
            computer: System::here().zip(Arch::here()),
            place,
            key,
        };
        Self::with(settings, Store::new(folder.join(FOLDER)))
    }

    fn with(settings: Settings, store: Store) -> Self {
        let (wishes, heard) = mpsc::channel(WISHES);
        let state = watch::Sender::default();
        let shared = Arc::<Mutex<Shared>>::default();
        Self {
            way: Some(settings.way),
            driver: Mutex::new(Some(Driver {
                settings,
                store,
                heard,
                state: state.clone(),
                shared: Arc::clone(&shared),
            })),
            state,
            wishes,
            shared,
            task: Mutex::default(),
        }
    }

    /// One that finds nothing and says this, for scripts.
    #[cfg(feature = "stage")]
    pub(crate) fn pretended(told: Option<(UpdateWay, UpdateState)>) -> Self {
        let (way, state) = told.unzip();
        Self {
            way,
            state: watch::Sender::new(state.unwrap_or_default()),
            wishes: mpsc::channel(WISHES).0,
            shared: Arc::default(),
            driver: Mutex::default(),
            task: Mutex::default(),
        }
    }

    /// Looks for new versions from now on. `leave` ends the app when one is being installed.
    /// Needs a tokio runtime.
    pub(crate) fn begin(&self, leave: impl Fn() + Send + Sync + 'static) {
        if let Some(driver) = self.driver.lock().take() {
            *self.task.lock() = Some(tokio::spawn(driver.run(Arc::new(leave))));
        }
    }

    pub(crate) const fn way(&self) -> Option<UpdateWay> {
        self.way
    }

    pub(crate) fn state(&self) -> watch::Receiver<UpdateState> {
        self.state.subscribe()
    }

    /// What went wrong last, for whoever asks for help.
    pub(crate) fn trouble(&self) -> Option<String> {
        self.shared.lock().trouble.clone()
    }

    pub(crate) fn look(&self) {
        self.wish(Wish::Look);
    }

    /// Ends the app and installs what is ready. Nothing happens if nothing is.
    pub(crate) fn install(&self) {
        self.wish(Wish::Install);
    }

    fn wish(&self, wish: Wish) {
        if self.wishes.try_send(wish).is_err() {
            tracing::info!("nobody can do that about updates now");
        }
    }

    /// The app has ended as somebody wanted. Installs what is ready, without starting it: they
    /// did not ask for that. If they did before, this is what to start as the very last thing.
    pub(crate) fn finish(&self) -> Option<PathBuf> {
        if let Some(task) = self.task.lock().take() {
            task.abort();
        }
        let (ready, next) = {
            let mut shared = self.shared.lock();
            (shared.ready.take(), shared.next.take())
        };
        if let Some((place, store, package)) = ready
            && let Err(error) = install(&place, &store, &package, false)
        {
            tracing::error!(%error, "the new version was not installed");
        }
        next
    }
}

/// How this app gets new versions.
struct Settings {
    address: Option<Url>,
    looks_by_itself: bool,
    way: UpdateWay,
    place: Option<Place>,
    key: Option<Key>,
    /// The version of this app.
    own: Option<Version>,
    computer: Option<(System, Arch)>,
}

fn key(text: Option<&str>) -> Option<Key> {
    let text = text.filter(|text| !text.trim().is_empty())?;
    text.parse()
        .inspect_err(|error| tracing::error!(%error, "this app was built with a wrong key"))
        .ok()
}

#[cfg(debug_assertions)]
fn is_elsewhere() -> bool {
    std::env::var_os(OTHER_ADDRESS).is_some()
}

#[cfg(not(debug_assertions))]
const fn is_elsewhere() -> bool {
    false
}

fn address() -> Option<Url> {
    #[cfg(debug_assertions)]
    if let Ok(other) = std::env::var(OTHER_ADDRESS) {
        return other.parse().ok();
    }
    source::RELEASES.parse().ok()
}

/// Who has to have signed what this app loads.
fn trusted() -> Option<Key> {
    let key = key(KEY);
    #[cfg(debug_assertions)]
    let key = key.or_else(|| self::key(std::env::var(OTHER_KEY).ok().as_deref()));
    key
}

/// Something that goes on, and what comes of it.
type Work = Pin<Box<dyn Future<Output = News> + Send>>;
type Leave = Arc<dyn Fn() + Send + Sync>;

/// Does what the [`Machine`] says, one thing at a time.
struct Driver {
    settings: Settings,
    store: Store,
    heard: mpsc::Receiver<Wish>,
    state: watch::Sender<UpdateState>,
    shared: Arc<Mutex<Shared>>,
}

impl Driver {
    async fn run(mut self, leave: Leave) {
        let source = self.settings.address.clone().map(Source::new);
        let Some(Ok(source)) = source else {
            tracing::error!("nobody can look for new versions");
            return;
        };
        let mut machine = Machine::new(self.settings.way);
        let mut received = watch::Sender::new(0).subscribe();
        let mut gauge = Gauge::new();
        let mut work: Work = Box::pin(std::future::pending());
        let mut look_at = Instant::now() + FIRST;
        let mut read_at = None::<Instant>;

        loop {
            let news = tokio::select! {
                news = &mut work => {
                    work = Box::pin(std::future::pending());
                    news
                }
                wish = self.heard.recv() => match wish {
                    Some(Wish::Look) => News::Look,
                    Some(Wish::Install) => News::Install,
                    None => return,
                },
                Ok(()) = received.changed() => gauge.read(*received.borrow_and_update()),
                () = sleep_until(look_at), if self.settings.looks_by_itself => News::Look,
                () = sleep_until(read_at.unwrap_or(look_at)), if read_at.is_some() => News::Read,
            };
            let goes_on = matches!(news, News::Received { .. } | News::Read);
            let task = machine.hear(news);
            if !goes_on {
                look_at = Instant::now() + machine.wait();
            }
            let is_said = *machine.state() == UpdateState::Newest;
            read_at = is_said.then(|| read_at.unwrap_or_else(|| Instant::now() + SAID));
            self.show(&machine);
            match task {
                Some(Task::Look) => work = self.look(source.clone()),
                Some(Task::Load(package)) => {
                    let (tell, hear) = watch::channel(0);
                    (received, gauge) = (hear, Gauge::new());
                    work = self.load(source.clone(), package, tell);
                }
                Some(Task::Install(package)) => work = self.install(package, Arc::clone(&leave)),
                None => {}
            }
        }
    }

    fn show(&self, machine: &Machine) {
        let place = self.settings.place.clone();
        self.shared.lock().ready = place
            .zip(machine.ready().cloned())
            .map(|(place, package)| (place, self.store.clone(), package));
        self.state.send_if_modified(|state| {
            let is_new = state != machine.state();
            if is_new {
                state.clone_from(machine.state());
            }
            is_new
        });
    }

    fn look(&self, source: Source) -> Work {
        let shared = Arc::clone(&self.shared);
        let (key, place) = (self.settings.key.clone(), self.settings.place.clone());
        let (own, computer) = (self.settings.own, self.settings.computer);
        let store = self.store.clone();
        Box::pin(async move {
            let release = source.release(key.as_ref()).await;
            let offer = release.map(|release| match (release, own) {
                (Release::Signed(list), Some(own)) => {
                    way::offer(&list, own, place.as_ref(), computer)
                }
                (Release::Rumour(version), Some(own)) if way::is_newer(version, own) => {
                    Offer::ByHand(version)
                }
                // Also for an app that does not know its own version, and for a beta while the
                // newest release for everybody is one from before there were lists.
                _ => Offer::Nothing,
            });
            if matches!(offer, Ok(Offer::Nothing | Offer::ByHand(_))) {
                // Such as the package that this version came from.
                spawn_blocking(move || store.keep_only(None));
            }
            News::Found(remember(&shared, offer))
        })
    }

    fn load(&self, source: Source, package: Package, received: watch::Sender<u64>) -> Work {
        let (store, shared) = (self.store.clone(), Arc::clone(&self.shared));
        Box::pin(async move {
            let loaded = source.load(&package, &store, &received).await;
            News::Loaded(remember(&shared, loaded).is_some())
        })
    }

    fn install(&self, package: Package, leave: Leave) -> Work {
        let Some(place) = self.settings.place.clone() else {
            return Box::pin(std::future::ready(News::NotInstalled));
        };
        let (store, shared) = (self.store.clone(), Arc::clone(&self.shared));
        Box::pin(async move {
            let installed = spawn_blocking(move || install(&place, &store, &package, true));
            let installed = installed
                .await
                .unwrap_or_else(|error| Err(Trouble::Disk(std::io::Error::other(error))));
            match remember(&shared, installed) {
                Some(after) => {
                    if let After::Replaced(program) = after {
                        shared.lock().next = Some(program);
                    }
                    leave();
                    std::future::pending().await
                }
                None => News::NotInstalled,
            }
        })
    }
}

/// Keeps why something went wrong.
fn remember<T>(shared: &Mutex<Shared>, result: Result<T, Trouble>) -> Option<T> {
    match result {
        Ok(good) => {
            shared.lock().trouble = None;
            Some(good)
        }
        Err(trouble) => {
            tracing::warn!(error = %trouble, "there is trouble with a new version");
            shared.lock().trouble = Some(trouble.to_string());
            None
        }
    }
}

/// How fast something comes.
struct Gauge {
    since: Instant,
    /// What was there already when it began, or `None` before the first number.
    first: Option<u64>,
}

impl Gauge {
    fn new() -> Self {
        Self {
            since: Instant::now(),
            first: None,
        }
    }

    fn read(&mut self, bytes: u64) -> News {
        let came = bytes.saturating_sub(*self.first.get_or_insert(bytes));
        let millis = u64::try_from(self.since.elapsed().as_millis()).unwrap_or(u64::MAX);
        News::Received {
            bytes,
            per_second: came.saturating_mul(1000) / millis.max(1),
        }
    }
}

#[cfg(test)]
mod tests;
