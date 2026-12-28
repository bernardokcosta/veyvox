//! What somebody wants to be told about spaces and channels.

use axum::{
    Json, Router,
    extract::State,
    routing::{get, patch},
};
use serde_json::{Value, json};
use veyvox_domain::ids::{ConversationId, SpaceId};
use veyvox_protocol::NotificationSetting;
use veyvox_services::notification_settings::EditNotifications;

use super::{Body, Caller, Failed, Id};
use crate::Server;

pub(super) fn routes() -> Router<Server> {
    Router::new()
        .route("/users/@me/notification-settings", get(list))
        .route("/spaces/{id}/notification-settings", patch(edit_space))
        .route("/channels/{id}/notification-settings", patch(edit_channel))
}

async fn list(State(server): State<Server>, caller: Caller) -> Result<Json<Value>, Failed> {
    let settings = server.app.notification_settings(caller.id()).await?;
    Ok(Json(json!({ "settings": settings })))
}

async fn edit_space(
    State(server): State<Server>,
    caller: Caller,
    Id(id): Id<SpaceId>,
    Body(change): Body<EditNotifications>,
) -> Result<Json<NotificationSetting>, Failed> {
    Ok(Json(
        server
            .app
            .edit_space_notifications(caller.id(), id, change)
            .await?,
    ))
}

async fn edit_channel(
    State(server): State<Server>,
    caller: Caller,
    Id(id): Id<ConversationId>,
    Body(change): Body<EditNotifications>,
) -> Result<Json<NotificationSetting>, Failed> {
    Ok(Json(
        server
            .app
            .edit_channel_notifications(caller.id(), id, change)
            .await?,
    ))
}
