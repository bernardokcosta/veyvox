use serde::Serialize;

use crate::engine::GamePage;

/// The loudest a sound gets, for who turned them up.
const MAX_VOLUME: f64 = 2.0;

/// Something about sounds that our page does. It can play them; what is allowed is decided
/// before.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "sound", rename_all = "snake_case")]
#[expect(missing_docs, reason = "the names say it")]
pub enum Sound {
    /// Plays a file of the game once.
    File { path: String, volume: f64 },
    /// Plays a sound once that the game made itself.
    Registered { id: String, volume: f64 },
    /// Plays a file of the game as music, or goes on with it.
    Music {
        path: String,
        volume: f64,
        #[serde(rename = "loop")]
        is_loop: bool,
    },
    /// Holds the music.
    MusicPause,
    /// Makes the music louder or lower.
    MusicVolume { volume: f64 },
}

/// A sound that a game wants to have played.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Effect {
    pub(super) source: Source,
    pub(super) volume: f64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Source {
    File(String),
    Registered(String),
}

/// What a game wants of its music.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Music {
    Play(Track),
    Pause,
    Volume(f64),
}

#[derive(Debug, Clone, PartialEq)]
pub(super) struct Track {
    pub(super) path: String,
    pub(super) volume: f64,
    pub(super) is_loop: bool,
}

/// Decides what is heard. Music plays only while the game has whoever plays; sounds do
/// always, unless nothing is to be heard.
#[derive(Debug, Default)]
pub(super) struct Sounds {
    /// What would play now.
    track: Option<Track>,
}

const fn hears_music(page: &GamePage) -> bool {
    page.obstacle.is_none() && !page.audio.is_deafened
}

impl Sounds {
    #[expect(clippy::unused_self, reason = "it stands beside the music")]
    pub(super) fn play(&self, effect: Effect, page: &GamePage) -> Option<Sound> {
        if page.audio.is_deafened {
            return None;
        }
        let volume = (effect.volume * page.audio.sfx_volume).clamp(0.0, MAX_VOLUME);
        (volume > 0.0).then_some(match effect.source {
            Source::File(path) => Sound::File { path, volume },
            Source::Registered(id) => Sound::Registered { id, volume },
        })
    }

    pub(super) fn music(&mut self, music: Music, page: &GamePage) -> Option<Sound> {
        match music {
            Music::Play(track) => {
                self.track = Some(track);
                hears_music(page).then(|| self.go_on()).flatten()
            }
            Music::Pause => {
                self.track = None;
                Some(Sound::MusicPause)
            }
            Music::Volume(volume) => {
                if let Some(track) = &mut self.track {
                    track.volume = volume;
                }
                hears_music(page).then_some(Sound::MusicVolume { volume })
            }
        }
    }

    /// Something changed about whether music is heard. `was_held` says that this kept it
    /// from playing.
    pub(super) fn follow(&self, was_held: bool, page: &GamePage) -> Option<Sound> {
        if !hears_music(page) {
            return self.track.as_ref().map(|_| Sound::MusicPause);
        }
        was_held.then(|| self.go_on()).flatten()
    }

    fn go_on(&self) -> Option<Sound> {
        let track = self.track.as_ref().filter(|track| track.volume > 0.0)?;
        Some(Sound::Music {
            path: track.path.clone(),
            volume: track.volume,
            is_loop: track.is_loop,
        })
    }
}
