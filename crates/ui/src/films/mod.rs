//! Films and songs from files.
//!
//! Whoever shows one has a [`Film`]. It costs nothing until somebody plays it: then it is
//! opened in a program of its own, and closed when it is not on the page any more.

mod controls;
mod player;
mod screen;
mod timeline;

use std::{cell::Cell, cell::RefCell, collections::HashMap, rc::Rc};

use dioxus::prelude::*;
use veyvox_call::player::{
    FilmCanvas, FilmFacts, FilmId, FilmMoment, FilmSource, FilmState, PlayerNews, PlayerOrder,
};
use veyvox_client::{Origin, api::Api};

pub(crate) use self::player::{Player, Song};
use crate::{account::use_api, host::Wait};

/// What plays films: another program on a computer, the page itself in a browser.
pub trait Films {
    /// Tells it something. Comes back at once.
    fn order(&self, order: PlayerOrder);

    /// What happens next. Asked again after every answer, by one caller.
    fn next(&self) -> Wait<PlayerNews>;

    /// Whether it plays HEVC, which not every device can. The server only knows that some
    /// cannot.
    fn plays_hevc(&self) -> bool {
        false
    }

    /// The pictures of a film, as large as what they are in.
    ///
    /// # Errors
    ///
    /// As for any component.
    fn pictures(&self, film: FilmId) -> Element;
}

/// How far a film has come.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum Phase {
    /// Nobody wanted to see it yet.
    #[default]
    Closed,
    Opening,
    Open,
    /// It cannot be played.
    Failed,
}

/// What is known of a film, and what somebody chose for it.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Showing {
    phase: Phase,
    facts: FilmFacts,
    moment: FilmMoment,
    /// Whether there is a picture of it.
    is_seen: bool,
    /// In percent.
    volume: u16,
    is_muted: bool,
    /// In percent.
    speed: u16,
}

impl Default for Showing {
    fn default() -> Self {
        Self {
            phase: Phase::Closed,
            facts: FilmFacts::default(),
            moment: FilmMoment::default(),
            is_seen: false,
            volume: 100,
            is_muted: false,
            speed: 100,
        }
    }
}

impl Showing {
    fn hear(&mut self, news: &PlayerNews) {
        match news {
            PlayerNews::Opened(_, facts) => {
                self.phase = Phase::Open;
                self.facts = *facts;
            }
            PlayerNews::Now(_, moment) => self.moment = *moment,
            PlayerNews::Placed(_, place) => self.is_seen = place.is_some(),
            PlayerNews::Picture(_) => {}
            PlayerNews::Failed(_) => {
                self.phase = Phase::Failed;
                self.is_seen = false;
            }
        }
    }

    /// Whether it plays, or will as soon as it can.
    const fn is_wanted(&self) -> bool {
        matches!(self.moment.state, FilmState::Playing | FilmState::Waiting)
    }

    /// How loud it is.
    const fn loudness(&self) -> u16 {
        if self.is_muted { 0 } else { self.volume }
    }
}

/// Every film that is open, and the way to what plays them.
#[derive(Clone)]
struct Theater {
    films: Rc<dyn Films>,
    /// Whoever shows a film hears of it.
    showing: Rc<RefCell<HashMap<FilmId, Callback<PlayerNews>>>>,
    last: Rc<Cell<u32>>,
}

impl PartialEq for Theater {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.showing, &other.showing)
    }
}

/// Lets films be shown from here on.
pub(crate) fn use_theater_provider() {
    let films: Rc<dyn Films> = use_context();
    let theater = use_context_provider(|| Theater {
        films,
        showing: Rc::default(),
        last: Rc::default(),
    });
    use_future(move || {
        let theater = theater.clone();
        async move {
            loop {
                let news = theater.films.next().await;
                theater.hear(news);
            }
        }
    });
}

impl Theater {
    fn hear(&self, news: PlayerNews) {
        let (PlayerNews::Opened(id, _)
        | PlayerNews::Now(id, _)
        | PlayerNews::Placed(id, _)
        | PlayerNews::Picture(id)
        | PlayerNews::Failed(id)) = &news;
        let showing = self.showing.borrow().get(id).copied();
        let Some(tell) = showing else {
            // It was closed while this was on its way.
            return;
        };
        if matches!(news, PlayerNews::Failed(_)) {
            self.showing.borrow_mut().remove(id);
        }
        tell.call(news);
    }

    fn open(&self, source: FilmSource, tell: Callback<PlayerNews>, chosen: Showing) -> FilmId {
        let id = FilmId(self.last.get() + 1);
        self.last.set(id.0);
        self.showing.borrow_mut().insert(id, tell);
        self.films.order(PlayerOrder::Open(id, source));
        let loudness = chosen.loudness();
        self.films.order(PlayerOrder::Volume(id, loudness));
        if chosen.speed != 100 {
            self.films.order(PlayerOrder::Speed(id, chosen.speed));
        }
        id
    }
}

/// A film on the page.
#[derive(Clone, Copy, PartialEq)]
pub(crate) struct Film {
    theater: CopyValue<Theater>,
    source: CopyValue<FilmSource>,
    /// `None` until it is opened.
    id: Signal<Option<FilmId>>,
    showing: Signal<Showing>,
    tell: CopyValue<Callback<PlayerNews>>,
    /// Which part of the page shows it. Another one can come before the last is gone.
    screen: CopyValue<u32>,
}

/// Where a file is, as whoever plays it has to ask for it. The session goes only to the
/// server, and not even there: a file is for whoever knows its name.
fn source_of(address: &str, server: Option<&Origin>) -> FilmSource {
    match server {
        Some(server) if address.starts_with('/') => FilmSource::Server(server.at(address).into()),
        _ => FilmSource::Outside(address.to_owned()),
    }
}

/// The film at an address, for as long as this component is there.
pub(crate) fn use_film(address: &str) -> Film {
    let theater: Theater = use_context();
    let api = use_api();
    let film = use_hook(|| {
        let source = source_of(address, api.peek().as_ref().map(Api::origin));
        let mut showing = Signal::new(Showing::default());
        let tell = Callback::new(move |news: PlayerNews| showing.write().hear(&news));
        Film {
            theater: CopyValue::new(theater),
            source: CopyValue::new(source),
            id: Signal::new(None),
            showing,
            tell: CopyValue::new(tell),
            screen: CopyValue::new(0),
        }
    });
    use_drop(move || {
        let id = *film.id.peek();
        if let Some(id) = id {
            let theater = film.theater.peek();
            theater.showing.borrow_mut().remove(&id);
            theater.films.order(PlayerOrder::Close(id));
        }
    });
    film
}

impl Film {
    fn now(self) -> Showing {
        *self.showing.read()
    }

    fn peek(self) -> Showing {
        *self.showing.peek()
    }

    fn change(mut self, change: impl FnOnce(&mut Showing)) {
        change(&mut self.showing.write());
    }

    pub(crate) fn phase(self) -> Phase {
        self.showing.read().phase
    }

    /// How wide and high its pictures are, once it is open.
    pub(crate) fn shape(self) -> Option<(i64, i64)> {
        let (width, height) = self.showing.read().facts.size?;
        Some((width.into(), height.into()))
    }

    /// Learns what is in it, and shows how it begins.
    pub(crate) fn open(mut self) -> Option<FilmId> {
        let known = *self.id.peek();
        if known.is_some() || self.peek().phase == Phase::Failed {
            return known;
        }
        let source = self.source.peek().clone();
        let (tell, chosen) = (*self.tell.peek(), self.peek());
        let id = self.theater.peek().open(source, tell, chosen);
        self.id.set(Some(id));
        self.change(|it| it.phase = Phase::Opening);
        Some(id)
    }

    fn order(self, order: impl FnOnce(FilmId) -> PlayerOrder) {
        let id = *self.id.peek();
        if let Some(id) = id {
            self.theater.peek().films.order(order(id));
        }
    }

    fn play(self) {
        if self.open().is_some() {
            self.change(|it| it.moment.state = FilmState::Waiting);
            self.order(PlayerOrder::Play);
        }
    }

    fn pause(self) {
        self.change(|it| it.moment.state = FilmState::Paused);
        self.order(PlayerOrder::Pause);
    }

    fn toggle(self) {
        if self.peek().is_wanted() {
            self.pause();
        } else {
            self.play();
        }
    }

    fn seek(self, at_ms: u64) {
        let Showing { facts, moment, .. } = self.peek();
        let at_ms = facts.length_ms.map_or(at_ms, |length| at_ms.min(length));
        if self.peek().phase != Phase::Open || moment.at_ms == at_ms {
            return;
        }
        self.change(|it| {
            it.moment.at_ms = at_ms;
            if it.moment.state == FilmState::Over {
                it.moment.state = FilmState::Paused;
            }
        });
        self.order(|id| PlayerOrder::Seek(id, at_ms));
    }

    fn set_volume(self, percent: u16) {
        self.change(|it| {
            it.volume = percent;
            it.is_muted = percent == 0;
        });
        self.order(|id| PlayerOrder::Volume(id, percent));
    }

    /// Silent, or as loud as before. What was made silent bit by bit is heard again.
    fn toggle_sound(self) {
        self.change(|it| {
            it.is_muted = !it.is_muted;
            if !it.is_muted && it.volume == 0 {
                it.volume = 100;
            }
        });
        let loudness = self.peek().loudness();
        self.order(|id| PlayerOrder::Volume(id, loudness));
    }

    fn set_speed(self, percent: u16) {
        self.change(|it| it.speed = percent);
        self.order(|id| PlayerOrder::Speed(id, percent));
    }

    /// Another part of the page shows it from now on.
    fn new_screen(mut self) -> u32 {
        let number = *self.screen.peek() + 1;
        self.screen.set(number);
        number
    }

    /// Says how large a part of the page shows it.
    fn draw(self, screen: u32, longest: u32) {
        if *self.screen.peek() != screen {
            return;
        }
        let canvas = (longest > 0).then_some(FilmCanvas {
            longest,
            in_memory: false,
        });
        self.order(|id| PlayerOrder::Draw(id, canvas));
    }
}

#[cfg(test)]
mod tests;
