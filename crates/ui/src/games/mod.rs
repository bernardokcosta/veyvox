//! Games to play with the people in a call. See `docs/systems/games-platform.md`.

mod arcade;
mod button;
mod picker;
mod picture;
mod profile;
mod screen;
mod stage;
mod tile;

use veyvox_domain::ids::ConversationId;
use veyvox_protocol::games::{CreatedRoom, Features, GameRoom, Phase};

pub(crate) use self::{
    arcade::{adopted_values, is_about_games, use_arcade, use_arcade_provider},
    button::GamesButton,
    picker::Games,
    picture::GameIcon,
    profile::PlayedGame,
    stage::GameStage,
    tile::GameTile,
};

/// A room of a game, to play in or being played in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Seat {
    pub(crate) channel: ConversationId,
    pub(crate) game_id: String,
    pub(crate) version: String,
    pub(crate) room_id: String,
    pub(crate) features: Features,
}

impl Seat {
    pub(crate) fn in_room(channel: ConversationId, room: &GameRoom) -> Self {
        Self {
            channel,
            game_id: room.game_id.clone(),
            version: room.version.clone(),
            room_id: room.room_id.clone(),
            features: room.features,
        }
    }

    fn in_new_room(channel: ConversationId, game_id: String, room: CreatedRoom) -> Self {
        Self {
            channel,
            game_id,
            version: room.version,
            room_id: room.room_id,
            features: room.features,
        }
    }

    pub(crate) fn is_in(&self, room: &GameRoom) -> bool {
        self.game_id == room.game_id && self.room_id == room.room_id
    }
}

const fn phase_name(phase: Phase) -> &'static str {
    match phase {
        Phase::Lobby => "voice:games.phase.lobby",
        Phase::Playing => "voice:games.phase.playing",
        Phase::Finished => "voice:games.phase.finished",
    }
}
