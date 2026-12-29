//! What somebody does at this computer, for others to see: what the computer finds out,
//! what the person decided about it, and telling the server.

mod hint;
mod icons;
mod telling;

use std::{rc::Rc, sync::Arc};

use dioxus::prelude::*;
use tokio::sync::watch;
use veyvox_client::activity::{GameChoices, game_key};
use veyvox_protocol::{Activity, ActivityKind};

pub(crate) use hint::MusicHint;

use self::{icons::Icons, telling::use_telling};
use crate::{
    host::{Wait, use_host},
    own::{Own, use_own},
};

const CHOICES: &str = "games";

/// What finds out what somebody does, where there is something that can.
pub trait Detector {
    /// What they do, now and from now on, the most important first. How far something is
    /// that plays follows from when it began.
    fn activities(&self) -> watch::Receiver<Vec<Activity>>;

    /// Says which programs are games as well, in place of those before.
    fn bind(&self, games: Vec<Binding>);

    /// The programs that run and could be a game, to choose from.
    fn programs(&self) -> Wait<Vec<Program>>;

    /// Programs made for another system that run and could be a game, but are none that is
    /// known.
    fn unknown_programs(&self) -> Vec<Program>;

    /// The picture of a game, by the name in [`Detector::activities`]: a PNG, JPEG or WebP
    /// the server takes.
    fn icon(&self, game: &str) -> Wait<Option<Arc<[u8]>>>;

    /// Whether a player keeps to itself what it plays, but could tell if it was set to.
    fn hides_music(&self) -> watch::Receiver<bool>;
}

/// A program that is a game because somebody said so.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Binding {
    /// What others see.
    pub name: String,
    /// The program, as [`Program::process`] says it.
    pub process: String,
}

/// A program that runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Program {
    /// What people read.
    pub label: String,
    /// What it is known by.
    pub process: String,
}

/// What this account does, as far as this computer knows.
#[derive(Clone, Copy, PartialEq)]
pub(crate) struct Activities {
    detector: Signal<Option<Rc<dyn Detector>>>,
    detected: Signal<Vec<Activity>>,
    choices: Signal<GameChoices>,
    own: Signal<Own>,
}

impl Activities {
    /// What finds things out here.
    pub(crate) fn detector(self) -> Option<Rc<dyn Detector>> {
        self.detector.peek().clone()
    }

    /// The names of the games that run.
    pub(crate) fn running(self) -> Vec<String> {
        let detected = self.detected.read();
        let games = detected
            .iter()
            .filter(|it| it.kind == ActivityKind::Playing);
        games.map(|game| game.name.clone()).collect()
    }

    /// What the person decided.
    pub(crate) fn choices(self) -> GameChoices {
        self.choices.read().clone()
    }

    /// Decides something, for as long as this account is used on this device.
    pub(crate) fn choose(mut self, change: impl FnOnce(&mut GameChoices)) {
        self.choices.with_mut(change);
        self.own.peek().save(CHOICES, &*self.choices.peek());
    }

    /// Removes a game somebody added.
    pub(crate) fn remove(mut self, name: &str) {
        let key = game_key(name);
        let is_it = |it: &Activity| it.kind == ActivityKind::Playing && game_key(&it.name) == key;
        let is_running = self.detected.peek().iter().any(is_it);

        let mut goes_too = false;
        self.choose(|choices| goes_too = choices.remove_manual(name, is_running));
        if goes_too && is_running {
            // At once and not only when the computer looks again.
            self.detected.write().retain(|it| !is_it(it));
        }
    }
}

pub(crate) fn use_activities() -> Activities {
    use_context()
}

/// Finds out what somebody does and tells the server for as long as they are signed in,
/// for everything below.
pub(crate) fn use_activities_provider() {
    let host = use_host();
    let own = use_own();
    let activities = use_context_provider(|| Activities {
        detector: Signal::new(host.detector()),
        detected: Signal::new(Vec::new()),
        choices: Signal::new(
            own.load::<GameChoices>(CHOICES)
                .unwrap_or_default()
                .sensible(),
        ),
        own: Signal::new(own.clone()),
    });
    let icons = use_hook(|| Icons::load(activities.detector(), own));

    use_future(move || follow(activities));
    use_effect(move || {
        let choices = activities.choices.read();
        let games = choices.bound().map(|(name, process)| Binding {
            name: name.to_owned(),
            process: process.to_owned(),
        });
        bind(activities, games.collect());
    });
    use_drop(move || bind(activities, Vec::new()));
    use_telling(activities, icons);
}

fn bind(activities: Activities, games: Vec<Binding>) {
    if let Some(detector) = activities.detector() {
        detector.bind(games);
    }
}

async fn follow(mut activities: Activities) {
    let Some(detector) = activities.detector() else {
        return;
    };

    let mut told = detector.activities();
    loop {
        let now = told.borrow_and_update().clone();
        activities.detected.set(now);
        if told.changed().await.is_err() {
            // The app ends.
            return;
        }
    }
}
