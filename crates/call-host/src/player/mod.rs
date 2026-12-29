//! Plays films and songs from files, see [`veyvox_call::player`].

mod feeder;
mod film;
mod reel;
mod source;
mod store;
#[cfg(test)]
mod tests;

use std::collections::HashMap;

use anyhow::{Context as _, Result};
use reqwest::Client;
use tokio::runtime::Handle;
use veyvox_call::player::{FilmId, FilmSource, PlayerNews, PlayerOrder};
use veyvox_client::link::{http_client, outside_client};

use self::film::Film;
use crate::news::News;

/// More films than anybody plays at once. It is a limit for what goes wrong.
const MOST_FILMS: usize = 32;

/// The films that are open.
pub(crate) struct Player {
    films: HashMap<FilmId, Film>,
    server: Client,
    outside: Client,
    runtime: Handle,
    news: News<PlayerNews>,
}

impl Player {
    /// Needs a tokio runtime.
    pub(crate) fn new(news: News<PlayerNews>) -> Result<Self> {
        Ok(Self {
            films: HashMap::new(),
            server: http_client().context("no way to a server")?,
            outside: outside_client().context("no way to other servers")?,
            runtime: Handle::current(),
            news,
        })
    }

    /// Does what the app says.
    pub(crate) fn order(&mut self, order: PlayerOrder) {
        let (id, act): (_, fn(&Film)) = match order {
            PlayerOrder::Open(id, source) => return self.open(id, source),
            PlayerOrder::Close(id) => {
                self.films.remove(&id);
                return;
            }
            PlayerOrder::Seek(id, at_ms) => return self.with(id, |film| film.seek(at_ms)),
            PlayerOrder::Volume(id, percent) => {
                return self.with(id, |film| film.set_volume(percent));
            }
            PlayerOrder::Speed(id, percent) => {
                return self.with(id, |film| film.set_speed(percent));
            }
            PlayerOrder::Draw(id, canvas) => return self.with(id, |film| film.draw(canvas)),
            PlayerOrder::Play(id) => (id, Film::play),
            PlayerOrder::Pause(id) => (id, Film::pause),
        };
        self.with(id, act);
    }

    fn with(&self, id: FilmId, act: impl FnOnce(&Film)) {
        // One that failed is gone, and the app hears of it soon.
        if let Some(film) = self.films.get(&id) {
            act(film);
        }
    }

    fn open(&mut self, id: FilmId, source: FilmSource) {
        let place = match source {
            FilmSource::Server(address) => (self.server.clone(), address),
            FilmSource::Outside(address) => (self.outside.clone(), address),
        };
        let film = if self.films.len() < MOST_FILMS {
            Film::open(id, place, &self.runtime, &self.news)
        } else {
            Err(anyhow::anyhow!("too many films are open"))
        };
        match film {
            Ok(film) => {
                self.films.insert(id, film);
            }
            Err(problem) => {
                tracing::error!(%problem, "a film cannot be opened");
                self.news.tell(PlayerNews::Failed(id));
            }
        }
    }
}
