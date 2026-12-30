//! Games: installing them, where they can be played, and playing.

use std::collections::{BTreeMap, BTreeSet};

use axum::{
    Json, Router,
    body::Bytes,
    extract::{DefaultBodyLimit, FromRequestParts, OriginalUri, Path, Query, Request, State},
    http::{HeaderName, HeaderValue, StatusCode, header::CACHE_CONTROL, request::Parts},
    response::{IntoResponse, Response},
    routing::{get, patch, post},
};
use serde::{Deserialize, de::DeserializeOwned};
use serde_json::{Value, json};
use veyvox_domain::ids::{ConversationId, SpaceId};
use veyvox_protocol::{
    ErrorCode,
    games::{GameChange, InstallRequest, Permission},
};
use veyvox_services::games::{Page, Query as GameQuery, Ranking, RoomId};

use super::{Body, Caller, Failed, Id};
use crate::Server;

/// The largest message to a game, in bytes.
const MAX_MESSAGE: usize = 8 * 1024;
const MAX_ADDRESS: usize = 2048;
const RANKS: i64 = 25;
/// What others see in a game must not come from a cache.
const NO_STORE: [(HeaderName, HeaderValue); 1] =
    [(CACHE_CONTROL, HeaderValue::from_static("no-store"))];

pub(super) fn routes() -> Router<Server> {
    let messages = Router::new()
        .route("/channels/{id}/games/{game}/rooms", post(create))
        .route(
            "/channels/{id}/games/{game}/rooms/{room}",
            get(look).post(play),
        )
        .route(
            "/channels/{id}/games/{game}/rooms/{room}/realtime",
            post(enter),
        )
        .layer(DefaultBodyLimit::max(MAX_MESSAGE));

    Router::new()
        .route("/admin/games", get(installed).post(install))
        .route("/admin/games/preview", post(preview))
        .route("/admin/games/{game}", patch(change).delete(remove))
        .route("/admin/games/{game}/update", post(update))
        .route("/admin/games/{game}/rollback", post(roll_back))
        .route("/spaces/{id}/games", get(of_space))
        .route("/spaces/{id}/games/available", get(available))
        .route("/spaces/{id}/games/{game}", patch(enable))
        .route("/spaces/{id}/games/{game}/ranking", get(ranking))
        .route("/channels/{id}/games", get(rooms))
        .merge(messages)
}

/// `GET /api/admin/games`.
async fn installed(State(server): State<Server>, caller: Caller) -> Result<Json<Value>, Failed> {
    let games = server.app.installed_games(caller.id()).await?;
    Ok(Json(json!({ "games": games })))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PreviewRequest {
    manifest_url: String,
}

fn check_address(url: &str) -> Result<(), Failed> {
    if (1..=MAX_ADDRESS).contains(&url.len()) {
        Ok(())
    } else {
        Err(ErrorCode::ValidationFailed.into())
    }
}

/// `POST /api/admin/games/preview`: what a game asks for, before anything of it is here.
async fn preview(
    State(server): State<Server>,
    caller: Caller,
    Body(request): Body<PreviewRequest>,
) -> Result<Json<Value>, Failed> {
    check_address(&request.manifest_url)?;
    let preview = server
        .app
        .preview_game(caller.id(), request.manifest_url)
        .await?;
    Ok(Json(json!({ "preview": preview })))
}

/// `POST /api/admin/games`.
async fn install(
    State(server): State<Server>,
    caller: Caller,
    Body(request): Body<InstallRequest>,
) -> Result<(StatusCode, Json<Value>), Failed> {
    check_address(&request.manifest_url)?;
    let game = server.app.install_game(caller.id(), request).await?;
    Ok((StatusCode::CREATED, Json(json!({ "game": game }))))
}

/// `PATCH /api/admin/games/:gameId`.
async fn change(
    State(server): State<Server>,
    caller: Caller,
    Path(game): Path<String>,
    Body(change): Body<GameChange>,
) -> Result<Json<Value>, Failed> {
    let game = server.app.change_game(caller.id(), game, change).await?;
    Ok(Json(json!({ "game": game })))
}

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct UpdateRequest {
    /// What an admin agrees to that the game does not have yet.
    #[serde(default)]
    permissions: BTreeSet<Permission>,
}

/// `POST /api/admin/games/:gameId/update`.
async fn update(
    State(server): State<Server>,
    caller: Caller,
    Path(game): Path<String>,
    Optional(request): Optional<UpdateRequest>,
) -> Result<Json<Value>, Failed> {
    let granted = request.unwrap_or_default().permissions;
    let game = server.app.update_game(caller.id(), game, granted).await?;
    Ok(Json(json!({ "game": game })))
}

/// `POST /api/admin/games/:gameId/rollback`.
async fn roll_back(
    State(server): State<Server>,
    caller: Caller,
    Path(game): Path<String>,
) -> Result<Json<Value>, Failed> {
    let game = server.app.roll_back_game(caller.id(), game).await?;
    Ok(Json(json!({ "game": game })))
}

/// `DELETE /api/admin/games/:gameId`.
async fn remove(
    State(server): State<Server>,
    caller: Caller,
    Path(game): Path<String>,
) -> Result<StatusCode, Failed> {
    server.app.remove_game(caller.id(), game).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// `GET /api/spaces/:spaceId/games`.
async fn of_space(
    State(server): State<Server>,
    caller: Caller,
    Id(space_id): Id<SpaceId>,
) -> Result<Json<Value>, Failed> {
    let games = server.app.games_of_space(caller.id(), space_id).await?;
    Ok(Json(json!({ "games": games })))
}

/// `GET /api/spaces/:spaceId/games/available`.
async fn available(
    State(server): State<Server>,
    caller: Caller,
    Id(space_id): Id<SpaceId>,
) -> Result<Json<Value>, Failed> {
    let games = server.app.available_games(caller.id(), space_id).await?;
    Ok(Json(json!({ "games": games })))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Enabled {
    enabled: bool,
}

/// `PATCH /api/spaces/:spaceId/games/:gameId`.
async fn enable(
    State(server): State<Server>,
    caller: Caller,
    InSpace(space_id, game): InSpace,
    Body(Enabled { enabled }): Body<Enabled>,
) -> Result<Json<Value>, Failed> {
    let game = server
        .app
        .set_game_enabled(caller.id(), space_id, game, enabled)
        .await?;
    Ok(Json(json!({ "game": game })))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RankingQuery {
    limit: Option<i64>,
    offset: Option<i64>,
}

/// `GET /api/spaces/:spaceId/games/:gameId/ranking`.
async fn ranking(
    State(server): State<Server>,
    caller: Caller,
    InSpace(space_id, game): InSpace,
    OriginalUri(uri): OriginalUri,
) -> Result<([(HeaderName, HeaderValue); 1], Json<Ranking>), Failed> {
    let Query(query) =
        Query::<RankingQuery>::try_from_uri(&uri).map_err(|_| ErrorCode::InvalidBody)?;
    let page = Page {
        limit: query.limit.unwrap_or(RANKS),
        offset: query.offset.unwrap_or_default(),
    };
    let ranking = server
        .app
        .game_ranking(caller.id(), space_id, game, page)
        .await?;
    Ok((NO_STORE, Json(ranking)))
}

/// `GET /api/channels/:channelId/games`.
async fn rooms(
    State(server): State<Server>,
    caller: Caller,
    Id(channel_id): Id<ConversationId>,
) -> Result<([(HeaderName, HeaderValue); 1], Json<Value>), Failed> {
    let rooms = server.app.game_rooms(caller.id(), channel_id).await?;
    Ok((NO_STORE, Json(json!({ "rooms": rooms }))))
}

/// `POST /api/channels/:channelId/games/:gameId/rooms`.
async fn create(
    State(server): State<Server>,
    caller: Caller,
    Path((channel, game)): Path<(String, String)>,
    ForGame(query): ForGame,
    Optional(body): Optional<Value>,
) -> Result<Response, Failed> {
    let channel_id = channel.parse().map_err(|_| ErrorCode::ChannelNotFound)?;
    let body = body.unwrap_or_else(|| json!({}));
    let room = server
        .app
        .create_game_room(caller.id(), channel_id, game, body, query)
        .await?;
    Ok((StatusCode::CREATED, NO_STORE, Json(room)).into_response())
}

/// `GET /api/channels/:channelId/games/:gameId/rooms/:roomId`.
async fn look(
    State(server): State<Server>,
    caller: Caller,
    Room(room): Room,
    ForGame(query): ForGame,
) -> Result<Response, Failed> {
    let state = server.app.game_state(caller.id(), room, query).await?;
    Ok((NO_STORE, Json(state)).into_response())
}

/// `POST /api/channels/:channelId/games/:gameId/rooms/:roomId`.
async fn play(
    State(server): State<Server>,
    caller: Caller,
    Room(room): Room,
    ForGame(query): ForGame,
    Optional(body): Optional<Value>,
) -> Result<Response, Failed> {
    let body = body.unwrap_or_else(|| json!({}));
    let answer = server
        .app
        .play_in_room(caller.id(), room, body, query)
        .await?;
    Ok((NO_STORE, Json(answer)).into_response())
}

/// `POST /api/channels/:channelId/games/:gameId/rooms/:roomId/realtime`: where and with
/// what to connect to the other players, once.
async fn enter(
    State(server): State<Server>,
    caller: Caller,
    Room(room): Room,
) -> Result<Response, Failed> {
    let admission = server.app.enter_game_room(caller.id(), &room)?;
    Ok((NO_STORE, Json(admission)).into_response())
}

/// A JSON body that can be missing.
struct Optional<T>(Option<T>);

impl<S: Send + Sync, T: DeserializeOwned> axum::extract::FromRequest<S> for Optional<T> {
    type Rejection = Failed;

    async fn from_request(request: Request, state: &S) -> Result<Self, Failed> {
        let body = Bytes::from_request(request, state)
            .await
            .map_err(|_| ErrorCode::ValidationFailed)?;
        if body.trim_ascii().is_empty() {
            return Ok(Self(None));
        }
        let body = serde_json::from_slice(&body).map_err(|_| ErrorCode::ValidationFailed)?;
        Ok(Self(body))
    }
}

/// A game in a space.
struct InSpace(SpaceId, String);

impl<S: Send + Sync> FromRequestParts<S> for InSpace {
    type Rejection = Failed;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Failed> {
        let Path((space, game)) = Path::<(String, String)>::from_request_parts(parts, state)
            .await
            .map_err(|_| ErrorCode::GameNotFound)?;
        Ok(Self(
            space.parse().map_err(|_| ErrorCode::SpaceNotFound)?,
            game,
        ))
    }
}

/// A room of a game in a call.
struct Room(RoomId);

impl<S: Send + Sync> FromRequestParts<S> for Room {
    type Rejection = Failed;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Failed> {
        let Path((channel, game_id, room_id)) =
            Path::<(String, String, String)>::from_request_parts(parts, state)
                .await
                .map_err(|_| ErrorCode::GameRoomNotFound)?;
        Ok(Self(RoomId {
            channel_id: channel.parse().map_err(|_| ErrorCode::ChannelNotFound)?,
            game_id,
            room_id,
        }))
    }
}

/// The query of a request to a game. A name that is there twice has no value.
struct ForGame(GameQuery);

impl<S: Send + Sync> FromRequestParts<S> for ForGame {
    type Rejection = Failed;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Failed> {
        let Query(pairs) = Query::<Vec<(String, String)>>::from_request_parts(parts, state)
            .await
            .map_err(|_| ErrorCode::ValidationFailed)?;
        let mut values = BTreeMap::new();
        for (name, value) in pairs {
            values
                .entry(name)
                .and_modify(|value| *value = None)
                .or_insert(Some(value));
        }
        Ok(Self(
            values
                .into_iter()
                .filter_map(|(name, value)| Some((name, value?)))
                .collect(),
        ))
    }
}
