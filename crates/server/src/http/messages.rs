//! Messages of channels.

use axum::{
    Json, Router,
    extract::{Query, State},
    http::StatusCode,
    routing::{get, patch},
};
use serde::Deserialize;
use veyvox_domain::ids::{ConversationId, MessageId};
use veyvox_protocol::{CreateMessage, Message};
use veyvox_services::messages::{channel::Sent, history::Page};

use super::{Body, Caller, Done, Failed, Id};
use crate::Server;

pub(super) fn routes() -> Router<Server> {
    Router::new()
        .route("/channels/{id}/messages", get(history).post(send))
        .route("/messages/{id}", patch(edit).delete(delete))
}

/// Which page of a conversation.
#[derive(Deserialize)]
pub(super) struct PageQuery {
    before: Option<String>,
    after: Option<String>,
    limit: Option<String>,
}

impl PageQuery {
    pub(super) fn page(&self) -> Result<Page, Failed> {
        Ok(Page::parse(
            self.before.as_deref(),
            self.after.as_deref(),
            self.limit.as_deref(),
        )?)
    }
}

async fn history(
    State(server): State<Server>,
    caller: Caller,
    Id(id): Id<ConversationId>,
    Query(query): Query<PageQuery>,
) -> Result<Json<Vec<Message>>, Failed> {
    let messages = server
        .app
        .channel_history(caller.id(), id, query.page()?)
        .await?;
    Ok(Json(messages))
}

/// The answer to somebody who sends a message.
pub(super) fn answer_sent(sent: Sent) -> (StatusCode, Json<Message>) {
    match sent {
        Sent::Now(message) => (StatusCode::CREATED, Json(*message)),
        Sent::Before(message) => (StatusCode::OK, Json(*message)),
    }
}

async fn send(
    State(server): State<Server>,
    caller: Caller,
    Id(id): Id<ConversationId>,
    Body(request): Body<CreateMessage>,
) -> Result<(StatusCode, Json<Message>), Failed> {
    let sent = server.app.send_message(caller.id(), id, request).await?;
    Ok(answer_sent(sent))
}

/// A new text for a message.
#[derive(Deserialize)]
pub(super) struct Edit {
    #[serde(default)]
    pub(super) content: String,
}

async fn edit(
    State(server): State<Server>,
    caller: Caller,
    Id(id): Id<MessageId>,
    Body(request): Body<Edit>,
) -> Result<Json<Message>, Failed> {
    Ok(Json(
        server
            .app
            .edit_message(caller.id(), id, &request.content)
            .await?,
    ))
}

async fn delete(
    State(server): State<Server>,
    caller: Caller,
    Id(id): Id<MessageId>,
) -> Result<Done, Failed> {
    server.app.delete_message(caller.id(), id).await?;
    Ok(Done)
}
