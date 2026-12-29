//! Bringing pictures of games to the server.

use std::{cell::RefCell, collections::HashSet, rc::Rc, time::Duration};

use dioxus::prelude::ReadableExt;
use tokio::sync::Notify;
use veyvox_client::{activity::GameIcons, time::timeout};

use super::Detector;
use crate::{desk::Desk, host::now_ms, own::Own};

const NAME: &str = "game-icons";
/// How long others wait for a picture before they are told of a game without one.
const PATIENCE: Duration = Duration::from_secs(4);

/// The pictures the server has. Nothing on the screen depends on them, and one can arrive
/// after somebody signed out, so these are no signals.
#[derive(Clone)]
pub(super) struct Icons(Rc<Shelf>);

struct Shelf {
    detector: Option<Rc<dyn Detector>>,
    own: Own,
    known: RefCell<GameIcons>,
    /// The games whose pictures are on their way.
    moving: RefCell<HashSet<String>>,
    arrived: Notify,
}

impl Icons {
    pub(super) fn load(detector: Option<Rc<dyn Detector>>, own: Own) -> Self {
        Self(Rc::new(Shelf {
            known: RefCell::new(own.load(NAME).unwrap_or_default()),
            detector,
            own,
            moving: RefCell::default(),
            arrived: Notify::new(),
        }))
    }

    pub(super) fn known(&self) -> GameIcons {
        self.0.known.borrow().clone()
    }

    /// Brings the pictures of games the server should have. It waits for those the server
    /// does not have, but not for long. They go on their way also when nobody waits.
    pub(super) async fn bring(&self, desk: Desk, games: impl Iterator<Item = &str>) {
        let games: Vec<_> = games.collect();
        for game in &games {
            if self.0.known.borrow().wants(game, now_ms()) {
                self.send(desk, (*game).to_owned());
            }
        }

        let is_awaited = || {
            let (known, moving) = (self.0.known.borrow(), self.0.moving.borrow());
            let is_missing = |game: &&str| moving.contains(*game) && known.url(game).is_none();
            games.iter().any(is_missing)
        };
        let waiting = async {
            while is_awaited() {
                self.0.arrived.notified().await;
            }
        };
        // Without its picture a game is still worth telling about.
        let _ = timeout(PATIENCE, waiting).await;
    }

    fn send(&self, desk: Desk, game: String) {
        if !self.0.moving.borrow_mut().insert(game.clone()) {
            return;
        }

        let icons = Rc::clone(&self.0);
        desk.spawn(async move {
            let address = icons.upload(desk, &game).await;
            icons.keep(&game, address);
        });
    }
}

impl Shelf {
    /// Where the server has the picture now. Nothing if there is none or the server does not
    /// take it: a game without a picture is shown with a sign, so nobody has to know.
    async fn upload(&self, desk: Desk, game: &str) -> Option<String> {
        let api = desk.account.peek().clone()?;
        let picture = self.detector.as_ref()?.icon(game).await?;
        let answer = api.upload_game_icon(&picture).await;

        let kept = answer.inspect_err(|failure| tracing::debug!(?failure, "no picture of a game"));
        Some(kept.ok()?.url)
    }

    fn keep(&self, game: &str, address: Option<String>) {
        match address {
            Some(address) => self.known.borrow_mut().uploaded(game, address, now_ms()),
            None => self.known.borrow_mut().missed(game, now_ms()),
        }
        self.own.save(NAME, &*self.known.borrow());
        self.moving.borrow_mut().remove(game);
        self.arrived.notify_waiters();
    }
}
