//! The sounds of a space.

use axum::{
    Json, Router,
    extract::{Request, State},
    http::StatusCode,
    routing::{get, patch, post},
};
use serde::Deserialize;
use veyvox_domain::ids::{ConversationId, ItemId, SpaceId};
use veyvox_protocol::ErrorCode;
use veyvox_services::soundboard::{
    Label, MAX_SOUND, Sound, SoundUpload, Soundboard, SoundboardSettings,
};

use super::{Body, Caller, Done, Failed, Id, answer::Ids, pictures};
use crate::Server;

pub fn routes() -> Router<Server> {
    Router::new()
        .route("/spaces/{id}/soundboard", get(open).post(add))
        .route("/spaces/{id}/soundboard/settings", patch(change))
        .route(
            "/spaces/{id}/soundboard/{sound_id}",
            patch(relabel).delete(remove),
        )
        .route("/spaces/{id}/soundboard/{sound_id}/play", post(play))
}

/// `GET /api/spaces/:id/soundboard`.
async fn open(
    State(server): State<Server>,
    caller: Caller,
    Id(space_id): Id<SpaceId>,
) -> Result<Json<Soundboard>, Failed> {
    Ok(Json(server.app.soundboard(caller.id(), space_id).await?))
}

/// `PATCH /api/spaces/:id/soundboard/settings`.
async fn change(
    State(server): State<Server>,
    caller: Caller,
    Id(space_id): Id<SpaceId>,
    Body(settings): Body<SoundboardSettings>,
) -> Result<Json<SoundboardSettings>, Failed> {
    let settings = server
        .app
        .change_soundboard(caller.id(), space_id, settings)
        .await?;
    Ok(Json(settings))
}

/// `POST /api/spaces/:id/soundboard`.
async fn add(
    State(server): State<Server>,
    Id(space_id): Id<SpaceId>,
    request: Request,
) -> Result<(StatusCode, Json<Sound>), Failed> {
    let (mut parts, body) = request.into_parts();
    let user_id = pictures::sender(&mut parts, &server).await?;
    let upload: SoundUpload = pictures::read(body, MAX_SOUND).await?;
    let sound = server.app.add_sound(user_id, space_id, upload).await?;
    Ok((StatusCode::CREATED, Json(sound)))
}

/// `PATCH /api/spaces/:id/soundboard/:soundId`.
async fn relabel(
    State(server): State<Server>,
    caller: Caller,
    Ids(space_id, sound_id): Ids<SpaceId, ItemId>,
    Body(label): Body<Label>,
) -> Result<Json<Sound>, Failed> {
    let sound = server
        .app
        .relabel_sound(caller.id(), space_id, sound_id, label)
        .await?;
    Ok(Json(sound))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Playing {
    channel_id: String,
}

/// `POST /api/spaces/:id/soundboard/:soundId/play`.
async fn play(
    State(server): State<Server>,
    caller: Caller,
    Ids(space_id, sound_id): Ids<SpaceId, ItemId>,
    Body(Playing { channel_id }): Body<Playing>,
) -> Result<Done, Failed> {
    let channel_id: ConversationId = channel_id.parse().map_err(|_| ErrorCode::ChannelNotFound)?;
    server
        .app
        .play_sound(caller.id(), space_id, sound_id, channel_id)
        .await?;
    Ok(Done)
}

/// `DELETE /api/spaces/:id/soundboard/:soundId`.
async fn remove(
    State(server): State<Server>,
    caller: Caller,
    Ids(space_id, sound_id): Ids<SpaceId, ItemId>,
) -> Result<Done, Failed> {
    server
        .app
        .delete_sound(caller.id(), space_id, sound_id)
        .await?;
    Ok(Done)
}
