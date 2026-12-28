//! Reactions to messages of channels and direct conversations.

use axum::{
    Json, Router,
    extract::{Path, State},
    routing::put,
};
use serde_json::{Value, json};
use veyvox_domain::ids::MessageId;
use veyvox_protocol::ErrorCode;

use super::{Caller, Failed};
use crate::Server;

pub(super) fn routes() -> Router<Server> {
    Router::new().route("/messages/{id}/reactions/{emoji}", put(add).delete(remove))
}

async fn add(
    State(server): State<Server>,
    caller: Caller,
    Path((id, emoji)): Path<(String, String)>,
) -> Result<Json<Value>, Failed> {
    let changed = server.app.react(caller.id(), message(&id)?, emoji).await?;
    Ok(answer(changed))
}

async fn remove(
    State(server): State<Server>,
    caller: Caller,
    Path((id, emoji)): Path<(String, String)>,
) -> Result<Json<Value>, Failed> {
    let changed = server
        .app
        .unreact(caller.id(), message(&id)?, emoji)
        .await?;
    Ok(answer(changed))
}

fn message(id: &str) -> Result<MessageId, ErrorCode> {
    id.parse().map_err(|_| ErrorCode::MessageNotFound)
}

fn answer(changed: bool) -> Json<Value> {
    Json(json!({ "success": true, "changed": changed }))
}
