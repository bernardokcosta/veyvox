//! Commands of bots, giving them, and answering them.

use axum::{
    Json, Router,
    extract::{Path, Query, State},
    http::StatusCode,
    routing::{get, post},
};
use serde::Deserialize;
use serde_json::{Value, json};
use veyvox_protocol::commands::Invoked;
use veyvox_services::bots::commands::{Answered, InChat, Invocation, Response};

use super::{Body, Caller, Failed};
use crate::Server;

pub(super) fn routes() -> Router<Server> {
    Router::new()
        .route("/bots/@me/commands", get(own).put(replace))
        .route("/commands", get(list))
        .route("/interactions", post(invoke))
        .route("/interactions/{id}/respond", post(respond))
}

async fn own(State(server): State<Server>, caller: Caller) -> Result<Json<Value>, Failed> {
    let commands = server.app.own_commands(caller.id()).await?;
    Ok(Json(json!({ "commands": commands })))
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Commands {
    commands: Value,
}

async fn replace(
    State(server): State<Server>,
    caller: Caller,
    Body(request): Body<Commands>,
) -> Result<Json<Value>, Failed> {
    let commands = server
        .app
        .replace_commands(caller.id(), &request.commands)
        .await?;
    Ok(Json(json!({ "commands": commands })))
}

async fn list(
    State(server): State<Server>,
    caller: Caller,
    Query(chat): Query<InChat>,
) -> Result<Json<Value>, Failed> {
    let commands = server.app.chat_commands(caller.id(), &chat).await?;
    Ok(Json(json!({ "commands": commands })))
}

async fn invoke(
    State(server): State<Server>,
    caller: Caller,
    Body(request): Body<Invocation>,
) -> Result<(StatusCode, Json<Invoked>), Failed> {
    let invoked = server.app.invoke_command(caller.id(), request).await?;
    Ok((StatusCode::CREATED, Json(invoked)))
}

async fn respond(
    State(server): State<Server>,
    caller: Caller,
    Path(id): Path<String>,
    Body(response): Body<Response>,
) -> Result<(StatusCode, Json<Answered>), Failed> {
    let answered = server.app.answer_command(caller.id(), id, response).await?;
    Ok((StatusCode::CREATED, Json(answered)))
}
