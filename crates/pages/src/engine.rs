//! What the app and the engine say to each other.
//!
//! One engine shows several pages at once, each with a number that the app gives it and
//! never uses again.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;
pub use veyvox_call::engine::Place;
use veyvox_domain::ids::{ConversationId, SpaceId, UserId};
use veyvox_protocol::games::Admission;

use crate::realtime::{NoAdmission, People};

/// One page that is open.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct PageId(pub u32);

/// What a page is.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PageSource {
    /// A game, in a room.
    Game(Box<GamePage>),
    /// A player of another site, which starts by itself.
    Player(PlayerPage),
}

/// Who plays here, as the game learns it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[expect(missing_docs, reason = "the names say it")]
pub struct Player {
    pub id: UserId,
    pub username: String,
    pub display_name: String,
    pub avatar_url: Option<String>,
}

/// How a game may be heard.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Audio {
    /// Whether nothing is heard at all.
    #[serde(rename = "deafened")]
    pub is_deafened: bool,
    /// How loud sounds are, 1 for as they are.
    pub sfx_volume: f64,
}

/// A game that is played in a room, and everything it learns when it starts.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GamePage {
    /// The server it is from, such as `https://chat.example.com`.
    pub server: String,
    /// The game.
    pub game_id: String,
    /// The version of the room.
    pub version: String,
    /// The room.
    pub room_id: String,
    /// The channel with the call.
    pub channel_id: ConversationId,
    /// The space of it.
    pub space_id: SpaceId,
    /// What it is called, for whoever cannot see it.
    pub title: String,
    /// Who plays.
    pub user: Player,
    /// The language of the app.
    pub locale: String,
    /// Whether to move less.
    pub reduced_motion: bool,
    /// How it may be heard.
    pub audio: Audio,
    /// What is between it and whoever plays, if anything is.
    pub obstacle: Option<Obstacle>,
    /// Whether it is seen.
    pub visibility: Visibility,
    /// Whether this client is in the call it belongs to.
    pub is_in_call: bool,
    /// Who is in the call.
    pub people: People,
    /// What it kept before.
    pub stored: BTreeMap<String, String>,
}

/// A player of another site.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlayerPage {
    /// The server somebody is signed in to. The other site learns where it is shown, as it
    /// does from a browser.
    pub server: String,
    /// The player, as the server named it.
    pub address: String,
    /// What it plays, for whoever cannot see it.
    pub title: String,
    /// Which one it is.
    pub kind: PlayerKind,
    /// The language of the app.
    pub locale: String,
}

/// The kinds of players. A video learns from where it is shown, and may do a little more.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[expect(missing_docs, reason = "the names say it")]
pub enum PlayerKind {
    Video,
    Rich,
}

/// Why somebody who sits here does not play right now.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Obstacle {
    /// The game is not on the screen.
    Hidden,
    /// Another window is in front.
    Window,
    /// A dialog is.
    Covered,
    /// The call comes back.
    Reconnecting,
    /// Whoever plays hears nothing.
    Deafened,
}

/// Whether a game is on the screen, and what took it away.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Visibility {
    /// It is.
    Shown,
    /// Somebody made it small.
    Minimized,
    /// Somebody looks at something else in the app.
    Navigated,
    /// The app is not seen.
    PageHidden,
}

impl Visibility {
    /// Whether it is on the screen.
    #[must_use]
    pub const fn is_shown(self) -> bool {
        matches!(self, Self::Shown)
    }
}

/// How a screen is held.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[expect(missing_docs, reason = "the names say it")]
pub enum Orientation {
    #[default]
    Any,
    Landscape,
    Portrait,
}

/// How a game wants the screen, or has it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Presentation {
    /// All of it, without anything of the app. Only phones do that.
    #[serde(rename = "immersive")]
    pub is_immersive: bool,
    /// Held this way.
    pub orientation: Orientation,
    /// It does not go dark.
    pub keep_awake: bool,
}

/// How a page is shown.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PageCanvas {
    /// In pixels of the screen.
    pub width: u32,
    /// In pixels of the screen.
    pub height: u32,
    /// How many of them one pixel of the page is.
    pub scale: f64,
    /// Pictures a second, at most.
    pub rate: u32,
    /// The screen that it is on, by the number of the system for it. Only Windows has one.
    pub screen: Option<u64>,
    /// Whether the window cannot have them from the graphics card.
    pub in_memory: bool,
}

/// What of the keyboard and the mouse is held, a bit each.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Held(pub u16);

impl Held {
    /// A shift key.
    pub const SHIFT: Self = Self(1);
    /// A control key.
    pub const CONTROL: Self = Self(1 << 1);
    /// An alt key.
    pub const ALT: Self = Self(1 << 2);
    /// The key of the system.
    pub const META: Self = Self(1 << 3);
    /// The main button of the mouse.
    pub const LEFT: Self = Self(1 << 4);
    /// The wheel.
    pub const MIDDLE: Self = Self(1 << 5);
    /// The other button.
    pub const RIGHT: Self = Self(1 << 6);

    /// These too, if `is_held`.
    #[must_use]
    pub const fn and(self, other: Self, is_held: bool) -> Self {
        if is_held {
            Self(self.0 | other.0)
        } else {
            self
        }
    }

    /// Whether all of these are held.
    #[must_use]
    pub const fn has(self, other: Self) -> bool {
        self.0 & other.0 == other.0
    }
}

/// A button of the mouse.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[expect(missing_docs, reason = "the names say it")]
pub enum Button {
    Left,
    Middle,
    Right,
}

/// A place on a page, in its own pixels from the upper left corner.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
#[expect(missing_docs, reason = "the names say it")]
pub struct Spot {
    pub x: f64,
    pub y: f64,
}

/// What somebody does with a page.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Input {
    /// The mouse is here now.
    Move(Spot, Held),
    /// It left the page.
    Leave,
    /// It moved while the page has it for itself.
    Turn(Spot),
    /// A button went down or up, the second time in a row for a double click.
    Button {
        /// Where.
        at: Spot,
        /// Which.
        button: Button,
        /// Whether it is held now.
        is_down: bool,
        /// How many times in a row.
        count: u8,
        /// What else is held.
        held: Held,
    },
    /// The wheel was turned: how far the page goes right and down.
    Wheel {
        /// Where the mouse is.
        at: Spot,
        /// How far.
        by: Spot,
        /// What is held.
        held: Held,
    },
    /// A key went down or up.
    Key {
        /// `KeyboardEvent.code`: where it is on the keyboard.
        code: String,
        /// `KeyboardEvent.key`: what it means.
        key: String,
        /// What it writes.
        text: Option<String>,
        /// Whether it is held now.
        is_down: bool,
        /// Whether that is so because it was held for long.
        is_repeat: bool,
        /// What else is held.
        held: Held,
    },
    /// Text that no key stands for: an input method wrote it.
    Write(String),
    /// The page got the keyboard, or lost it.
    Focus(bool),
    /// The page does not have the mouse for itself any more.
    Release,
    /// The page does not have the whole screen any more.
    Shrink,
}

/// What changes about a game while it is open.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Fact {
    /// How it may be heard.
    Audio(Audio),
    /// What is between it and whoever plays.
    Obstacle(Option<Obstacle>),
    /// Whether it is seen.
    Visibility(Visibility),
    /// The language of the app.
    Locale(String),
    /// Who is in the call.
    People(People),
    /// Whether this client is in the call.
    InCall(bool),
    /// How it has the screen now.
    Presentation(Presentation),
    /// The server says that something in the room is different.
    Changed,
}

/// What the app tells the engine.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "about", content = "order", rename_all = "snake_case")]
pub enum PageOrder {
    /// Opens a page.
    Open(PageId, PageSource),
    /// Whether and how it is seen. It goes on without.
    Draw(PageId, Option<PageCanvas>),
    /// Somebody does something with it.
    Input(PageId, Input),
    /// Something about a game changed.
    Fact(PageId, Fact),
    /// What the server says to a [`Wish::Ask`].
    Answer(PageId, Answer),
    /// What the server says to a [`Wish::Admit`].
    Admission(PageId, Result<Admission, NoAdmission>),
    /// Forgets a page.
    Close(PageId),
    /// Where all pages are heard from now on, by the name of the system for the device.
    /// The default one without.
    Speakers(Option<String>),
}

/// What a game asks the server.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Endpoint {
    /// How the room is.
    State,
    /// Somebody does something in it.
    Command,
    /// The ranking of the space.
    Ranking,
}

/// A question of a game. It names neither the room nor the person: those are known.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Question {
    /// The answer has the same.
    pub request_id: String,
    /// What it is about.
    pub endpoint: Endpoint,
    /// What stands behind the address.
    pub query: BTreeMap<String, String>,
    /// What is sent, for a command.
    pub body: Option<Value>,
}

/// What came of a [`Question`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Answer {
    /// The one of the question.
    pub request_id: String,
    /// What the server said.
    pub result: Result<Value, Refusal>,
}

/// Why a question has no answer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Refusal {
    /// As in HTTP.
    pub status: u16,
    /// In English.
    pub message: String,
    /// The code of the server.
    pub code: Option<String>,
}

/// What a game wants from the app.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Wish {
    /// Its page started, or started again.
    Ready,
    /// To say that its page speaks another version of the messages than this client, so that
    /// it cannot be played.
    Outdated,
    /// An answer from the server.
    Ask(Question),
    /// To be let in to the other players: [`PageOrder::Admission`] answers.
    Admit,
    /// It is connected to the other players, or not any more.
    Connected(bool),
    /// To keep something, or to forget it.
    Keep(String, Option<String>),
    /// To leave the room.
    Leave,
    /// To be made small.
    Minimize,
    /// It uses these keys, by `KeyboardEvent.code`.
    Keys(Vec<String>),
    /// It got a key that went down or up. Only needed where the app does not hear them.
    Key(String, bool),
    /// To have the screen in a certain way.
    Present(Presentation),
}

/// How the mouse looks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[expect(missing_docs, reason = "the names are those of CSS")]
pub enum Cursor {
    #[default]
    Default,
    None,
    Pointer,
    Text,
    VerticalText,
    Crosshair,
    Wait,
    Progress,
    Help,
    Move,
    Grab,
    Grabbing,
    NotAllowed,
    NoDrop,
    Copy,
    Alias,
    Cell,
    ContextMenu,
    ZoomIn,
    ZoomOut,
    ColResize,
    RowResize,
    EwResize,
    NsResize,
    NeswResize,
    NwseResize,
}

impl Cursor {
    /// As CSS writes it.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Default => "default",
            Self::None => "none",
            Self::Pointer => "pointer",
            Self::Text => "text",
            Self::VerticalText => "vertical-text",
            Self::Crosshair => "crosshair",
            Self::Wait => "wait",
            Self::Progress => "progress",
            Self::Help => "help",
            Self::Move => "move",
            Self::Grab => "grab",
            Self::Grabbing => "grabbing",
            Self::NotAllowed => "not-allowed",
            Self::NoDrop => "no-drop",
            Self::Copy => "copy",
            Self::Alias => "alias",
            Self::Cell => "cell",
            Self::ContextMenu => "context-menu",
            Self::ZoomIn => "zoom-in",
            Self::ZoomOut => "zoom-out",
            Self::ColResize => "col-resize",
            Self::RowResize => "row-resize",
            Self::EwResize => "ew-resize",
            Self::NsResize => "ns-resize",
            Self::NeswResize => "nesw-resize",
            Self::NwseResize => "nwse-resize",
        }
    }
}

/// What the engine tells the app.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "about", content = "news", rename_all = "snake_case")]
pub enum PageNews {
    /// Where its pictures are from now on, or that there are none any more.
    Placed(PageId, Option<Place>),
    /// There is a new picture of it.
    Picture(PageId),
    /// How the mouse looks over it.
    Cursor(PageId, Cursor),
    /// It wants the whole screen, or not any more.
    FullScreen(PageId, bool),
    /// It wants the mouse for itself, or not any more.
    Grab(PageId, bool),
    /// Somebody opened a link in it that leads away.
    Link(PageId, String),
    /// A game wants something.
    Wish(PageId, Wish),
    /// It cannot be shown, or not any more.
    Failed(PageId),
}

impl PageNews {
    /// Which page this is about.
    #[must_use]
    pub const fn page(&self) -> PageId {
        match self {
            Self::Placed(page, _)
            | Self::Picture(page)
            | Self::Cursor(page, _)
            | Self::FullScreen(page, _)
            | Self::Grab(page, _)
            | Self::Link(page, _)
            | Self::Wish(page, _)
            | Self::Failed(page) => *page,
        }
    }
}
