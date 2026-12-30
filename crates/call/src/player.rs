//! What the app and the program that plays films say to each other.
//!
//! Films and songs are files that anybody sent, so they are read in a process of their own:
//! one that is broken ends that and nothing else. It plays several at once, each with a
//! number that the app gives it and never uses again.

use serde::{Deserialize, Serialize};

use crate::engine::Place;

/// What the program that carries calls is started with to play films instead.
pub const ARGUMENT: &str = "player";
/// What the program for calls is started with to make a film lighter. After it come the film and
/// where the new one goes. It says how much of a hundred is done, and fails if the film stays as
/// it is.
pub const LIGHTER: &str = "lighter";

/// One film or song that is open.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct FilmId(pub u32);

/// Where a film is.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FilmSource {
    /// On the server that somebody is signed in to.
    Server(String),
    /// Anywhere else. That is asked without telling it anything about this client.
    Outside(String),
}

/// How the pictures of a film are shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FilmCanvas {
    /// How long the longer side is on the screen, in pixels. Pictures are never larger.
    pub longest: u32,
    /// Whether the window cannot have them from the graphics card.
    pub in_memory: bool,
}

/// What the program is told.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "about", content = "order", rename_all = "snake_case")]
pub enum PlayerOrder {
    /// Opens a film, which does not play yet.
    Open(FilmId, FilmSource),
    /// Plays it, from the beginning if it was over.
    Play(FilmId),
    /// Stops it where it is.
    Pause(FilmId),
    /// Goes to another place, in milliseconds.
    Seek(FilmId, u64),
    /// How loud it is, in percent.
    Volume(FilmId, u16),
    /// How fast it is, in percent.
    Speed(FilmId, u16),
    /// Whether and how it is seen.
    Draw(FilmId, Option<FilmCanvas>),
    /// Forgets it.
    Close(FilmId),
}

/// What is known once a film is open.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FilmFacts {
    /// How long it is, in milliseconds.
    pub length_ms: Option<u64>,
    /// How wide and high its pictures are. A song has none.
    pub size: Option<(u32, u32)>,
    /// Whether there is something to hear.
    pub has_sound: bool,
}

/// What a film does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FilmState {
    /// Nothing, until it is told to.
    #[default]
    Paused,
    /// It wants to go on, but not enough of it has arrived.
    Waiting,
    /// It plays.
    Playing,
    /// It was played to its end.
    Over,
}

/// Where a film is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FilmMoment {
    /// What it does.
    pub state: FilmState,
    /// How far it is, in milliseconds.
    pub at_ms: u64,
    /// Up to where it has arrived, about.
    pub loaded_ms: u64,
}

/// What the program says.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "about", content = "news", rename_all = "snake_case")]
pub enum PlayerNews {
    /// It is open.
    Opened(FilmId, FilmFacts),
    /// Something of this has changed. Said several times a second while it plays.
    Now(FilmId, FilmMoment),
    /// Where its pictures are from now on, or that there are none any more.
    Placed(FilmId, Option<Place>),
    /// There is a new picture of it.
    Picture(FilmId),
    /// It cannot be played, or not any more.
    Failed(FilmId),
}
