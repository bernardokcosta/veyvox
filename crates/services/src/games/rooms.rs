//! What players do: open rooms of games, play in them, and connect to each other.
//!
//! Only people who sit in a call can play, and only in the rooms of that call.

use std::{collections::BTreeMap, sync::Arc};

use futures_util::future::join_all;
use serde::{Deserialize, Serialize, Serializer};
use serde_json::{Map, Value};
use veyvox_domain::{
    ids::{ConversationId, SpaceId, UserId},
    permissions::Permissions,
};
use veyvox_plugins::{CallError, Instance, RawValue, Thrown};
use veyvox_protocol::{ChannelKind, ErrorCode, play::Simulation};

use super::{
    host::PROGRESSION_ERROR,
    library::{self, game_id as check_id},
    manifest::{OptionalPermission, Permission},
    runtime::Version,
};
use crate::{App, Failure, Result, play::Admission};

/// The longest id a game may give a room.
const MAX_ROOM_ID: usize = 128;
const UNAUTHORIZED: u16 = 401;

/// Which room.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct RoomId {
    /// The voice channel it belongs to.
    pub channel_id: ConversationId,
    /// The game.
    pub game_id: String,
    /// The id the game gave it.
    pub room_id: String,
}

/// What the players of a room can do besides playing. This is decided when the room is
/// opened, and stays.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Features {
    /// Whether their clients can send each other messages in real time.
    #[serde(
        rename = "realtime",
        skip_serializing_if = "is_off",
        serialize_with = "one"
    )]
    pub is_realtime: bool,
    /// Whether they may be connected directly, and so learn each other's address.
    #[serde(
        rename = "realtimeDirect",
        skip_serializing_if = "is_off",
        serialize_with = "one"
    )]
    pub is_direct: bool,
    /// Whether the rules of the game are calculated on the server.
    #[serde(
        rename = "realtimeSimulation",
        skip_serializing_if = "is_off",
        serialize_with = "one"
    )]
    pub is_simulated: bool,
}

#[expect(clippy::trivially_copy_pass_by_ref, reason = "serde calls it so")]
const fn is_off(is_on: &bool) -> bool {
    !*is_on
}

/// Features have a version, which is the first one of each so far.
#[expect(clippy::trivially_copy_pass_by_ref, reason = "serde calls it so")]
fn one<S: Serializer>(_: &bool, serializer: S) -> Result<S::Ok, S::Error> {
    serializer.serialize_u8(1)
}

/// A room that is open.
pub(super) struct Room {
    pub version: Arc<Version>,
    pub features: Features,
    /// What its rules on the server begin with.
    pub setup: Value,
}

impl Room {
    fn simulation(&self) -> Option<Simulation> {
        let path = self.version.files.simulation.as_ref()?;
        Some(Simulation {
            module: self.version.file(None, path)?,
            setup: self.setup.clone(),
        })
    }
}

/// A room that was just opened.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CreatedRoom {
    /// Its id.
    pub room_id: String,
    /// The version it runs.
    pub version: String,
    /// What its players may do.
    pub features: Features,
    /// What the game says to whoever opened it.
    pub result: Option<Box<RawValue>>,
}

#[derive(Deserialize)]
struct Created {
    #[serde(rename = "roomId")]
    room_id: String,
    result: Option<Box<RawValue>>,
    #[serde(default)]
    simulation: Value,
}

/// The query of a request, which is for the game.
pub type Query = BTreeMap<String, String>;

impl App {
    /// The rooms of games in a call, as each game describes them, with their features.
    ///
    /// # Errors
    ///
    /// Refuses with `channel_not_found`, `forbidden` or `game_voice_required`.
    pub async fn game_rooms(
        &self,
        user_id: UserId,
        channel_id: ConversationId,
    ) -> Result<Vec<Map<String, Value>>> {
        self.game_channel(user_id, channel_id)?;
        let mut versions: Vec<Arc<Version>> = Vec::new();
        for (id, room) in &self.games.state.lock().rooms {
            let is_new = !versions
                .iter()
                .any(|version| Arc::ptr_eq(version, &room.version));
            if id.channel_id == channel_id && is_new {
                versions.push(Arc::clone(&room.version));
            }
        }
        versions.sort_by(|one, other| {
            (&one.game_id, &one.number).cmp(&(&other.game_id, &other.number))
        });

        let rooms = versions
            .iter()
            .map(|version| self.rooms_in(version, channel_id));
        Ok(join_all(rooms).await.into_iter().flatten().collect())
    }

    async fn rooms_in(
        &self,
        version: &Arc<Version>,
        channel_id: ConversationId,
    ) -> Vec<Map<String, Value>> {
        let Some(instance) = version.instance() else {
            return Vec::new();
        };
        let answer = match instance.call("listRooms", (channel_id,)).await {
            Ok(answer) => answer,
            Err(error) => {
                tracing::error!(game = version.game_id, %error, "a game does not say its rooms");
                return Vec::new();
            }
        };

        let mut rooms: Vec<Map<String, Value>> =
            serde_json::from_str(answer.get()).unwrap_or_default();
        let state = self.games.state.lock();
        rooms.retain_mut(|room| {
            let id = RoomId {
                channel_id,
                game_id: version.game_id.clone(),
                room_id: text(room, "roomId"),
            };
            // One that is not known cannot be entered either.
            let Some(known) = state.rooms.get(&id) else {
                return false;
            };
            let features = serde_json::to_value(known.features).unwrap_or_default();
            room.insert("features".to_owned(), features);
            true
        });
        rooms
    }

    /// Opens a room of a game in a call.
    ///
    /// # Errors
    ///
    /// Refuses like [`game_rooms`](Self::game_rooms), and with `game_not_found`,
    /// `game_disabled`, `rate_limited`, `game_crashed` or what the game says.
    pub async fn create_game_room(
        &self,
        user_id: UserId,
        channel_id: ConversationId,
        game_id: String,
        body: Value,
        query: Query,
    ) -> Result<CreatedRoom> {
        let space_id = self.game_channel(user_id, channel_id)?;
        check_id(&game_id)?;
        let id = game_id.clone();
        let (row, is_enabled) = self
            .store
            .read(move |connection| {
                let row = library::load(connection, &id)?.ok_or(ErrorCode::GameNotFound)?;
                let is_enabled = library::is_enabled(connection, space_id, &row.game)?;
                Ok::<_, Failure>((row, is_enabled))
            })
            .await?;
        if !is_enabled {
            return Err(ErrorCode::GameDisabled.into());
        }
        self.games.creations.take(user_id)?;

        let version = self.games.active(&game_id).ok_or(ErrorCode::GameNotFound)?;
        let features = Features {
            is_realtime: version.permissions.contains(&Permission::RealtimeData),
            is_direct: version.permissions.contains(&Permission::RealtimeData)
                && row.allows(OptionalPermission::RealtimeDirect),
            is_simulated: version.files.simulation.is_some(),
        };
        // The room must be known also if nobody waits for the answer any more.
        let app = self.clone();
        self.finish(async move {
            app.open_room(&version, features, (channel_id, user_id, body, query))
                .await
        })
        .await
    }

    async fn open_room(
        &self,
        version: &Arc<Version>,
        features: Features,
        arguments: (ConversationId, UserId, Value, Query),
    ) -> Result<CreatedRoom> {
        let _busy = version.busy();
        let channel_id = arguments.0;
        let instance = self.run_game(version).await?;
        let answer = ask(version, &instance, "createRoom", arguments).await?;
        let created = serde_json::from_str::<Created>(answer.get())
            .ok()
            .filter(|created| (1..=MAX_ROOM_ID).contains(&created.room_id.len()))
            .ok_or_else(|| {
                Failure::Broken(format!("{} opened a room without an id", version.game_id))
            })?;

        let mut state = self.games.state.lock();
        // Its rooms are dropped after this if it ends now.
        if !version.is_run_by(&instance) {
            return Err(ErrorCode::GameCrashed.into());
        }
        let id = RoomId {
            channel_id,
            game_id: version.game_id.clone(),
            room_id: created.room_id.clone(),
        };
        state.rooms.insert(
            id,
            Room {
                version: Arc::clone(version),
                features,
                setup: created.simulation,
            },
        );
        drop(state);
        Ok(CreatedRoom {
            room_id: created.room_id,
            version: version.number.clone(),
            features,
            result: created.result,
        })
    }

    /// What somebody sees in a room. All of it is the game's.
    ///
    /// # Errors
    ///
    /// Refuses like [`game_rooms`](Self::game_rooms), and with `game_not_found`,
    /// `game_room_not_found`, `game_crashed` or what the game says.
    pub async fn game_state(
        &self,
        user_id: UserId,
        room: RoomId,
        query: Query,
    ) -> Result<Box<RawValue>> {
        let (version, instance) = self.room_for(user_id, &room)?;
        let _busy = version.busy();
        let arguments = (room.room_id, room.channel_id, user_id, query);
        ask(&version, &instance, "getState", arguments).await
    }

    /// Does something in a room.
    ///
    /// # Errors
    ///
    /// Refuses like [`game_state`](Self::game_state), and with `rate_limited`.
    pub async fn play_in_room(
        &self,
        user_id: UserId,
        room: RoomId,
        body: Value,
        query: Query,
    ) -> Result<Box<RawValue>> {
        let (version, instance) = self.room_for(user_id, &room)?;
        self.games.commands.take(user_id)?;
        let _busy = version.busy();
        let arguments = (room.room_id, room.channel_id, user_id, body, query);
        ask(&version, &instance, "handleCommand", arguments).await
    }

    fn room_for(&self, user_id: UserId, id: &RoomId) -> Result<(Arc<Version>, Arc<Instance>)> {
        self.game_channel(user_id, id.channel_id)?;
        check_id(&id.game_id)?;
        let state = self.games.state.lock();
        let room = state.rooms.get(id).ok_or(ErrorCode::GameRoomNotFound)?;
        // It ended a moment ago, and its rooms are about to go.
        let instance = room.version.instance().ok_or(ErrorCode::GameCrashed)?;
        Ok((Arc::clone(&room.version), instance))
    }

    /// Lets somebody play in real time in the room they have open: tells them where to
    /// connect, and `veyvox-play` that they come. Good for one connection.
    ///
    /// # Errors
    ///
    /// Refuses with `channel_not_found`, `forbidden` or `game_voice_required`, with
    /// `game_room_not_found` if they do not show that they have this room open, with
    /// `forbidden` if the game does not connect its players, and with `rate_limited` or
    /// `game_channel_unavailable`.
    pub fn enter_game_room(&self, user_id: UserId, id: &RoomId) -> Result<Admission> {
        self.game_channel(user_id, id.channel_id)?;
        if !self.shows_room(user_id, id) {
            return Err(ErrorCode::GameRoomNotFound.into());
        }
        let (features, simulation) = {
            let state = self.games.state.lock();
            let room = state.rooms.get(id).ok_or(ErrorCode::GameRoomNotFound)?;
            (room.features, room.simulation())
        };
        if !features.is_realtime {
            return Err(ErrorCode::Forbidden.into());
        }
        self.games.connections.take(user_id)?;

        let admission = self.enter_arena(user_id, id, features.is_direct, || simulation)?;
        // Nobody would close it, or take them out, if that happened meanwhile.
        if !self.games.state.lock().rooms.contains_key(id) {
            self.close_arena(id);
            return Err(ErrorCode::GameRoomNotFound.into());
        }
        if !self.shows_room(user_id, id) {
            self.leave_arena(user_id);
            return Err(ErrorCode::GameRoomNotFound.into());
        }
        Ok(admission)
    }

    /// Whether everybody in the call sees that somebody has this room open.
    fn shows_room(&self, user_id: UserId, id: &RoomId) -> bool {
        self.voice
            .place_of(user_id)
            .filter(|place| place.room == id.channel_id)
            .and_then(|place| place.status.game)
            .is_some_and(|game| game.game_id == id.game_id && game.room_id == id.room_id)
    }

    /// What a game says to the rules of one of its rooms.
    pub(super) fn tell_simulation(
        &self,
        version: &Arc<Version>,
        room_id: &str,
        message: Value,
    ) -> Result<(), Thrown> {
        if version.files.simulation.is_none() {
            return Err(Thrown::new("The manifest has no entry.simulation"));
        }
        let (id, simulation) = {
            let state = self.games.state.lock();
            let (id, room) = state
                .rooms
                .iter()
                .find(|(id, room)| id.room_id == room_id && Arc::ptr_eq(&room.version, version))
                .ok_or_else(|| Thrown::new(format!("There is no room \"{room_id}\" yet")))?;
            (id.clone(), room.simulation())
        };
        self.tell_arena(&id, message, || simulation);
        Ok(())
    }

    /// Tells a game what the rules of one of its rooms said.
    pub(crate) async fn tell_game(&self, id: &RoomId, message: Value) {
        let version = {
            let state = self.games.state.lock();
            state.rooms.get(id).map(|room| Arc::clone(&room.version))
        };
        let Some(version) = version else { return };
        let Some(instance) = version.instance() else {
            return;
        };

        let _busy = version.busy();
        let arguments = (&id.room_id, id.channel_id, message);
        if let Err(CallError::Thrown(error)) = instance.call("handleSimulation", arguments).await {
            tracing::error!(
                game = version.game_id,
                version = version.number,
                error = error.message,
                "a game failed at what its rules say"
            );
        }
    }

    /// The space of a voice channel, for a person who sits in its call.
    fn game_channel(&self, user_id: UserId, channel_id: ConversationId) -> Result<SpaceId> {
        let space_id = self
            .voice_space(user_id, channel_id)
            .ok_or(ErrorCode::ChannelNotFound)?;
        if !self.is_person(user_id) {
            return Err(ErrorCode::Forbidden.into());
        }

        let is_seated = self.voice.place_of(user_id).is_some_and(|place| {
            place.room == channel_id && self.hub.is_session_connected(user_id, place.session)
        });
        if is_seated {
            Ok(space_id)
        } else {
            Err(ErrorCode::GameVoiceRequired.into())
        }
    }

    /// Whether somebody is in a call where they may be.
    pub(super) fn plays_in(&self, user_id: UserId, channel_id: ConversationId) -> bool {
        let place = self.voice.place_of(user_id);
        place.is_some_and(|place| place.room == channel_id)
            && self.voice_space(user_id, channel_id).is_some()
    }

    /// The space of a voice channel, if somebody may be in its call.
    fn voice_space(&self, user_id: UserId, channel_id: ConversationId) -> Option<SpaceId> {
        let space = self.facts.space_of(channel_id)?;
        let is_voice = space.channels.get(&channel_id)?.kind == ChannelKind::Voice;
        let own = space.permissions_in(channel_id, user_id, self.facts.is_admin(user_id));
        let may_enter = own.allows(Permissions::VIEW_CHANNEL.union(Permissions::CONNECT));

        (is_voice && may_enter && space.members.contains_key(&user_id)).then_some(space.id)
    }

    /// Does all of something also if whoever asked for it does not wait.
    pub(super) async fn finish<T: Send + 'static>(
        &self,
        work: impl Future<Output = Result<T>> + Send + 'static,
    ) -> Result<T> {
        self.runtime
            .spawn(work)
            .await
            .map_err(|error| Failure::Broken(error.to_string()))?
    }
}

fn text(fields: &Map<String, Value>, name: &str) -> String {
    fields
        .get(name)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned()
}

/// Asks a game for something on behalf of a player.
async fn ask(
    version: &Version,
    instance: &Instance,
    method: &str,
    arguments: impl Serialize,
) -> Result<Box<RawValue>> {
    match instance.call(method, arguments).await {
        Ok(answer) => Ok(answer),
        Err(CallError::Ended(_)) => Err(ErrorCode::GameCrashed.into()),
        Err(CallError::Thrown(thrown)) => Err(refusal(version, &thrown)),
    }
}

/// A game says no with the code of an error. Anything else is a mistake in the game.
fn refusal(version: &Version, thrown: &Thrown) -> Failure {
    if thrown.name == PROGRESSION_ERROR {
        return ErrorCode::InvalidBody.into();
    }
    let code = ErrorCode::ALL
        .iter()
        .find(|code| code.as_str() == thrown.message)
        // A client would think that its own session is over.
        .filter(|code| code.status() != UNAUTHORIZED);
    match code {
        Some(code) => (*code).into(),
        None => Failure::Broken(format!("{} {}: {thrown}", version.game_id, version.number)),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn features_that_a_room_does_not_have_are_not_mentioned() {
        let features = |is_realtime, is_direct| {
            serde_json::to_value(Features {
                is_realtime,
                is_direct,
                is_simulated: false,
            })
            .unwrap()
        };

        assert_eq!(features(false, false), json!({}));
        assert_eq!(features(true, false), json!({ "realtime": 1 }));
        assert_eq!(
            features(true, true),
            json!({ "realtime": 1, "realtimeDirect": 1 })
        );
    }
}
