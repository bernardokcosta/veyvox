//! Games: which there are, where they can be played, and their rooms.

use std::collections::{BTreeMap, BTreeSet};

use reqwest::Method;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use url::form_urlencoded;
use veyvox_domain::ids::{ConversationId, SpaceId};
use veyvox_protocol::games::{
    Admission, AvailableGame, CreatedRoom, GameChange, GameRoom, InstallPreview, InstallRequest,
    InstalledGame, Permission, SpaceGame,
};

use super::{Answer, Api, SLOW_PATIENCE};

/// An answer about one game.
#[derive(Deserialize)]
struct One<Game> {
    game: Game,
}

/// An answer about several.
#[derive(Deserialize)]
struct Several<Game> {
    games: Vec<Game>,
}

impl Api {
    /// The games of the instance, for its admins.
    ///
    /// # Errors
    ///
    /// Refused for whoever is no admin.
    pub async fn installed_games(&self) -> Answer<Vec<InstalledGame>> {
        let answer: Several<_> = self.get("/admin/games").await?;
        Ok(answer.games)
    }

    /// What the game with this manifest is and wants, before anything of it is there.
    ///
    /// # Errors
    ///
    /// Says why, if there is no game that can be installed.
    pub async fn preview_game(&self, manifest_url: &str) -> Answer<InstallPreview> {
        #[derive(Serialize)]
        #[serde(rename_all = "camelCase")]
        struct Question<'a> {
            manifest_url: &'a str,
        }
        #[derive(Deserialize)]
        struct Preview {
            preview: InstallPreview,
        }
        let question = Question { manifest_url };
        let path = "/admin/games/preview";
        let answer: Preview = self
            .ask_within(SLOW_PATIENCE, Method::POST, path, Some(&question))
            .await?;
        Ok(answer.preview)
    }

    /// Installs a game. The server fetches it, which takes a while.
    ///
    /// # Errors
    ///
    /// Refused if its manifest is not the one the admin saw any more.
    pub async fn install_game(&self, request: &InstallRequest) -> Answer<InstalledGame> {
        let answer: One<_> = self
            .ask_within(SLOW_PATIENCE, Method::POST, "/admin/games", Some(request))
            .await?;
        Ok(answer.game)
    }

    /// Switches something about a game.
    ///
    /// # Errors
    ///
    /// `game_not_found`.
    pub async fn change_game(&self, id: &str, change: &GameChange) -> Answer<InstalledGame> {
        let path = format!("/admin/games/{id}");
        let answer: One<_> = self.ask(Method::PATCH, &path, Some(change)).await?;
        Ok(answer.game)
    }

    /// Looks for a newer version of a game and installs it. One that wants more than it
    /// has is only installed with these permissions, otherwise it waits.
    ///
    /// # Errors
    ///
    /// Says why, if the game cannot be had.
    pub async fn update_game(
        &self,
        id: &str,
        permissions: &BTreeSet<Permission>,
    ) -> Answer<InstalledGame> {
        #[derive(Serialize)]
        struct Granted<'a> {
            permissions: &'a BTreeSet<Permission>,
        }
        let path = format!("/admin/games/{id}/update");
        let answer: One<_> = self
            .ask_within(
                SLOW_PATIENCE,
                Method::POST,
                &path,
                Some(&Granted { permissions }),
            )
            .await?;
        Ok(answer.game)
    }

    /// Returns to the version from before.
    ///
    /// # Errors
    ///
    /// Refused if there is none.
    pub async fn roll_back_game(&self, id: &str) -> Answer<InstalledGame> {
        let path = format!("/admin/games/{id}/rollback");
        let answer: One<_> = self
            .ask_within(SLOW_PATIENCE, Method::POST, &path, None::<&()>)
            .await?;
        Ok(answer.game)
    }

    /// Takes a game away.
    ///
    /// # Errors
    ///
    /// `game_not_found`.
    pub async fn remove_game(&self, id: &str) -> Answer<()> {
        let path = format!("/admin/games/{id}");
        self.tell(Method::DELETE, &path, None::<&()>).await
    }

    /// The games a space can switch on and off.
    ///
    /// # Errors
    ///
    /// Refused without `MANAGE_SPACE`.
    pub async fn games_of_space(&self, id: SpaceId) -> Answer<Vec<SpaceGame>> {
        let answer: Several<_> = self.get(&format!("/spaces/{id}/games")).await?;
        Ok(answer.games)
    }

    /// Switches a game on or off in a space.
    ///
    /// # Errors
    ///
    /// Refused without `MANAGE_SPACE`.
    pub async fn set_game_enabled(
        &self,
        space: SpaceId,
        id: &str,
        enabled: bool,
    ) -> Answer<SpaceGame> {
        #[derive(Serialize)]
        struct Choice {
            enabled: bool,
        }
        let path = format!("/spaces/{space}/games/{id}");
        let answer: One<_> = self
            .ask(Method::PATCH, &path, Some(&Choice { enabled }))
            .await?;
        Ok(answer.game)
    }

    /// The games that can be played in a space.
    ///
    /// # Errors
    ///
    /// Refused for whoever is not in it.
    pub async fn available_games(&self, id: SpaceId) -> Answer<Vec<AvailableGame>> {
        let answer: Several<_> = self.get(&format!("/spaces/{id}/games/available")).await?;
        Ok(answer.games)
    }

    /// The rooms of games that are open in a call. One that its game describes in a way
    /// nobody can read is left out.
    ///
    /// # Errors
    ///
    /// `game_voice_required` for whoever is not in the call.
    pub async fn game_rooms(&self, channel: ConversationId) -> Answer<Vec<GameRoom>> {
        #[derive(Deserialize)]
        struct Rooms {
            rooms: Vec<Value>,
        }
        let answer: Rooms = self.get(&format!("/channels/{channel}/games")).await?;
        Ok(readable(answer.rooms))
    }

    /// Opens a room of a game in a call.
    ///
    /// # Errors
    ///
    /// `game_voice_required` for whoever is not in the call, `game_disabled`, or what the
    /// game says.
    pub async fn create_game_room(
        &self,
        channel: ConversationId,
        game: &str,
    ) -> Answer<CreatedRoom> {
        let path = format!("/channels/{channel}/games/{game}/rooms");
        self.ask(Method::POST, &path, None::<&()>).await
    }

    /// Where and with what to connect to the other players of a room, once.
    ///
    /// # Errors
    ///
    /// `forbidden` if the game may not do that, `game_voice_required` for whoever is not in
    /// the call, and `game_room_not_found`.
    pub async fn enter_game_room(&self, room: &RoomPath<'_>) -> Answer<Admission> {
        let path = format!("{}/realtime", room.path());
        self.ask(Method::POST, &path, None::<&()>).await
    }
}

/// Where a room of a game is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RoomPath<'a> {
    /// The channel with the call.
    pub channel: ConversationId,
    /// The game.
    pub game: &'a str,
    /// The room.
    pub room: &'a str,
}

impl RoomPath<'_> {
    fn path(&self) -> String {
        let Self {
            channel,
            game,
            room,
        } = self;
        format!("/channels/{channel}/games/{game}/rooms/{room}")
    }
}

/// What games ask. The server passes it on, and only the game knows what the answers mean.
/// What stands behind the address is the game's own, too.
impl Api {
    /// How a room is.
    ///
    /// # Errors
    ///
    /// Whatever the game says, or `game_voice_required`, `game_room_not_found`.
    pub async fn read_game_room(
        &self,
        room: &RoomPath<'_>,
        query: &BTreeMap<String, String>,
    ) -> Answer<Value> {
        self.get(&asked(&room.path(), query)).await
    }

    /// Does something in a room.
    ///
    /// # Errors
    ///
    /// Whatever the game says, or `game_voice_required`, `game_room_not_found`.
    pub async fn play_in_game_room(
        &self,
        room: &RoomPath<'_>,
        query: &BTreeMap<String, String>,
        body: Option<&Value>,
    ) -> Answer<Value> {
        let path = asked(&room.path(), query);
        self.ask(Method::POST, &path, body).await
    }

    /// Who is best at a game in a space.
    ///
    /// # Errors
    ///
    /// Refused for whoever is not in it, and for a game without a ranking.
    pub async fn game_ranking(
        &self,
        space: SpaceId,
        game: &str,
        query: &BTreeMap<String, String>,
    ) -> Answer<Value> {
        let path = format!("/spaces/{space}/games/{game}/ranking");
        self.get(&asked(&path, query)).await
    }
}

fn asked(path: &str, query: &BTreeMap<String, String>) -> String {
    if query.is_empty() {
        return path.to_owned();
    }
    let query = form_urlencoded::Serializer::new(String::new())
        .extend_pairs(query)
        .finish();
    format!("{path}?{query}")
}

impl Api {
    /// Whether the server has the picture of a game that is at an address of its own.
    /// Many games come without one.
    pub async fn has_picture(&self, address: &str) -> bool {
        let Some(path) = address.strip_prefix("/api") else {
            return false;
        };
        self.tell(Method::HEAD, path, None::<&()>).await.is_ok()
    }
}

fn readable(rooms: Vec<Value>) -> Vec<GameRoom> {
    rooms
        .into_iter()
        .filter_map(|room| match serde_json::from_value(room) {
            Ok(room) => Some(room),
            Err(error) => {
                tracing::warn!(%error, "a game describes a room that cannot be read");
                None
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use veyvox_protocol::games::{Features, Phase};

    use super::*;

    #[test]
    fn what_a_game_asks_stays_behind_the_address() {
        let query = |name: &str, value: &str| BTreeMap::from([(name.to_owned(), value.to_owned())]);

        assert_eq!(asked("/a", &BTreeMap::new()), "/a");
        assert_eq!(asked("/a", &query("turn", "3")), "/a?turn=3");
        assert_eq!(asked("/a", &query("#x", "../b&c")), "/a?%23x=..%2Fb%26c");
    }

    #[test]
    fn a_room_nobody_can_read_does_not_hide_the_others() {
        let good = json!({
            "roomId": "r1", "gameId": "dice", "version": "1.0.0", "phase": "lobby",
            "playerCount": 1, "maxPlayers": 4, "hostId": "7", "hostName": "Alice",
            "features": { "realtime": 1 }, "colour": "red",
        });
        let rooms = readable(vec![json!({ "roomId": "r0", "phase": "unheard of" }), good]);

        let [room] = &rooms[..] else {
            panic!("one can be read: {rooms:?}");
        };
        assert_eq!((room.room_id.as_str(), room.phase), ("r1", Phase::Lobby));
        assert_eq!(
            room.features,
            Features {
                is_realtime: true,
                ..Features::default()
            }
        );
    }
}
