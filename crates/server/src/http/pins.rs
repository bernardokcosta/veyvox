//! Pinned messages of channels and direct conversations.

use axum::{
    Json, Router,
    extract::State,
    http::StatusCode,
    routing::{delete, get, post},
};
use serde::Deserialize;
use serde_json::{Value, json};
use veyvox_domain::ids::{ConversationId, MessageId};
use veyvox_protocol::{ErrorCode, Pins};
use veyvox_services::pins::{PinBoard, Pinned};

use super::{Body, Caller, Done, Failed, Id, answer::Ids};
use crate::Server;

pub(super) fn routes() -> Router<Server> {
    Router::new()
        .merge(board::<true>("channels"))
        .merge(board::<false>("dm"))
}

/// Both kinds of conversation have the same paths.
fn board<const IS_CHANNEL: bool>(kind: &str) -> Router<Server> {
    Router::new()
        .route(
            &format!("/{kind}/{{id}}/pins"),
            get(list::<IS_CHANNEL>).post(pin::<IS_CHANNEL>),
        )
        .route(
            &format!("/{kind}/{{id}}/pins/ack"),
            post(acknowledge::<IS_CHANNEL>),
        )
        .route(
            &format!("/{kind}/{{id}}/pins/{{message_id}}"),
            delete(unpin::<IS_CHANNEL>),
        )
}

const fn named<const IS_CHANNEL: bool>(id: ConversationId) -> PinBoard {
    if IS_CHANNEL {
        PinBoard::Channel(id)
    } else {
        PinBoard::Dm(id)
    }
}

async fn list<const IS_CHANNEL: bool>(
    State(server): State<Server>,
    caller: Caller,
    Id(id): Id<ConversationId>,
) -> Result<Json<Pins>, Failed> {
    let board = named::<IS_CHANNEL>(id);
    Ok(Json(server.app.pins(caller.id(), board).await?))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct NewPin {
    message_id: Option<String>,
}

async fn pin<const IS_CHANNEL: bool>(
    State(server): State<Server>,
    caller: Caller,
    Id(id): Id<ConversationId>,
    Body(request): Body<NewPin>,
) -> Result<(StatusCode, Json<Value>), Failed> {
    let board = named::<IS_CHANNEL>(id);
    let message_id: MessageId = request
        .message_id
        .and_then(|id| id.parse().ok())
        .ok_or(ErrorCode::MessageNotFound)?;

    let pinned = server
        .app
        .pin_message(caller.id(), board, message_id)
        .await?;
    Ok(match pinned {
        Pinned::Now(pin) => (StatusCode::CREATED, Json(json!({ "pin": pin }))),
        Pinned::Before(pin) => (StatusCode::OK, Json(json!({ "pin": pin }))),
    })
}

async fn unpin<const IS_CHANNEL: bool>(
    State(server): State<Server>,
    caller: Caller,
    Ids(id, message_id): Ids<ConversationId, MessageId>,
) -> Result<Done, Failed> {
    let board = named::<IS_CHANNEL>(id);
    server
        .app
        .unpin_message(caller.id(), board, message_id)
        .await?;
    Ok(Done)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SeenPins {
    seen_at: i64,
}

async fn acknowledge<const IS_CHANNEL: bool>(
    State(server): State<Server>,
    caller: Caller,
    Id(id): Id<ConversationId>,
    Body(request): Body<SeenPins>,
) -> Result<Json<Value>, Failed> {
    let board = named::<IS_CHANNEL>(id);
    let seen_at = server
        .app
        .see_pins(caller.id(), board, request.seen_at)
        .await?;
    Ok(Json(json!({ "seenAt": seen_at })))
}
