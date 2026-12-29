//! What games can ask the server for.
//!
//! A game asks from its own thread and waits for the answer. Whether it may is decided
//! here, by what its manifest asked for.

use std::sync::{Arc, Weak};

use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::Value;
use tokio::runtime::Handle;
use veyvox_domain::ids::{ConversationId, SpaceId, UserId};
use veyvox_plugins::{Host, Thrown};
use veyvox_protocol::games::Permission;

use super::{
    progression::{self, Page, Refused, Round},
    rooms::RoomId,
    runtime::Version,
};
use crate::{App, Parts};

/// The name of an error that is about results. A game that lets it through means that
/// the request was wrong.
pub(super) const PROGRESSION_ERROR: &str = "GameProgressionError";

/// The server, as one version of a game sees it.
pub(super) struct GameHost {
    /// The server has the game, so the game does not have the server.
    parts: Weak<Parts>,
    runtime: Handle,
    version: Weak<Version>,
}

type Answer = Result<Value, Thrown>;

impl GameHost {
    pub fn new(app: &App, version: &Arc<Version>) -> Self {
        Self {
            parts: app.downgrade(),
            runtime: app.runtime.clone(),
            version: Arc::downgrade(version),
        }
    }

    /// Asks the database. This thread is the game's own, so it can wait.
    fn store<T>(&self, work: impl Future<Output = Result<T, Refused>>) -> Result<T, Thrown> {
        self.runtime
            .block_on(work)
            .map_err(|refused| match refused {
                Refused::Invalid(message) => Thrown {
                    name: PROGRESSION_ERROR.into(),
                    message,
                },
                Refused::Store(error) => {
                    tracing::error!(%error, "a game has no answer from the database");
                    Thrown::new("The server could not answer")
                }
            })
    }
}

impl Host for GameHost {
    fn call(&self, method: &str, arguments: Vec<Value>) -> Answer {
        let (Some(app), Some(version)) =
            (self.parts.upgrade().map(App::from), self.version.upgrade())
        else {
            return Err(Thrown::new("The server is stopping"));
        };
        let game_id = version.game_id.clone();
        let need = |permission| need(&version, permission);

        match method {
            "getChannelSpaceId" => {
                let (channel,): (String,) = read(arguments)?;
                let space = channel.parse().ok().and_then(|id| app.facts.space_of(id));
                answer(space.map(|space| space.id))
            }
            "isUserInVoice" => {
                need(Permission::VoicePresence)?;
                let (channel, user): (String, String) = read(arguments)?;
                let is_there = channel
                    .parse()
                    .ok()
                    .zip(user.parse().ok())
                    .is_some_and(|(channel, user)| app.plays_in(user, channel));
                answer(is_there)
            }
            "notifyChannel" => {
                let told: Notification = read(arguments)?;
                if let Ok(channel_id) = told.channel.parse::<ConversationId>() {
                    let id = RoomId {
                        channel_id,
                        game_id,
                        room_id: told.room,
                    };
                    app.tell_room_changed(&id, told.is_list_changed);
                }
                answer(())
            }
            "tellSimulation" => {
                need(Permission::RealtimeData)?;
                let (room, message): (String, Value) = read(arguments)?;
                app.tell_simulation(&version, &room, message)?;
                answer(())
            }
            "getProfiles" => {
                need(Permission::ProfilesRead)?;
                let (space, users): (SpaceId, Vec<Value>) = read(arguments)?;
                answer(
                    self.store(
                        app.store.read(move |connection| {
                            progression::profiles(connection, space, &users)
                        }),
                    )?,
                )
            }
            "progression.settleRound" => {
                need(Permission::RankingWrite)?;
                let (round,): (Round,) = read(arguments).map_err(about_results)?;
                answer(
                    self.store(
                        app.store
                            .write(move |write| progression::settle(write, &game_id, &round)),
                    )?,
                )
            }
            "progression.readRanking" => {
                need(Permission::RankingRead)?;
                let (space, viewer, page): (SpaceId, UserId, Page) =
                    read(arguments).map_err(about_results)?;
                answer(self.store(app.store.read(move |connection| {
                    progression::ranking_for_game(connection, &game_id, space, viewer, page)
                }))?)
            }
            "log.info" | "log.warn" | "log.error" => {
                log(&version, method, &arguments);
                answer(())
            }
            _ => Err(Thrown::new(format!("This server has no \"{method}\""))),
        }
    }

    fn print(&self, line: &str) {
        if let Some(version) = self.version.upgrade() {
            tracing::info!(game = version.game_id, version = version.number, "{line}");
        }
    }
}

/// `[channel, room, whether the list changed]`. The last one may be missing.
#[derive(Deserialize)]
#[serde(from = "Vec<Value>")]
struct Notification {
    channel: String,
    room: String,
    is_list_changed: Option<bool>,
}

impl From<Vec<Value>> for Notification {
    fn from(arguments: Vec<Value>) -> Self {
        let text = |at: usize| {
            let text = arguments.get(at).and_then(Value::as_str);
            text.unwrap_or_default().to_owned()
        };
        Self {
            channel: text(0),
            room: text(1),
            is_list_changed: arguments.get(2).and_then(Value::as_bool),
        }
    }
}

fn need(version: &Version, permission: Permission) -> Result<(), Thrown> {
    if version.permissions.contains(&permission) {
        return Ok(());
    }

    let name = serde_json::to_value(permission).unwrap_or_default();
    let name = name.as_str().unwrap_or_default();
    tracing::warn!(
        game = version.game_id,
        version = version.number,
        permission = name,
        "a game does what its manifest does not ask for"
    );
    Err(Thrown::new(format!(
        "The manifest does not ask for the permission \"{name}\""
    )))
}

fn read<T: DeserializeOwned>(arguments: Vec<Value>) -> Result<T, Thrown> {
    serde_json::from_value(Value::Array(arguments))
        .map_err(|error| Thrown::new(format!("Invalid arguments: {error}")))
}

fn about_results(error: Thrown) -> Thrown {
    Thrown {
        name: PROGRESSION_ERROR.into(),
        ..error
    }
}

fn answer(value: impl Serialize) -> Answer {
    serde_json::to_value(value).map_err(|error| Thrown::new(error.to_string()))
}

fn log(version: &Version, method: &str, arguments: &[Value]) {
    let message = arguments
        .first()
        .and_then(Value::as_str)
        .unwrap_or_default();
    let details = arguments
        .get(1)
        .filter(|details| !details.is_null())
        .map(ToString::to_string);
    let (game, version) = (&version.game_id, &version.number);
    match method {
        "log.error" => tracing::error!(game, version, details, "{message}"),
        "log.warn" => tracing::warn!(game, version, details, "{message}"),
        _ => tracing::info!(game, version, details, "{message}"),
    }
}
