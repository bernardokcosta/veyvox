//! Finding messages, and the messages around one.

use axum::{
    Json, Router,
    extract::{Query, State},
    routing::get,
};
use serde::Deserialize;
use veyvox_domain::ids::{ConversationId, MessageId};
use veyvox_protocol::{Contained, ErrorCode, FoundMessages, Message};
use veyvox_services::messages::search::Search;

use super::{Caller, Failed, Id, dms::DmId};
use crate::Server;

pub(super) fn routes() -> Router<Server> {
    Router::new()
        .route("/channels/{id}/search", get(search_channel))
        .route("/channels/{id}/messages/around", get(channel_around))
        .route("/dm/{id}/search", get(search_dm))
        .route("/dm/{id}/messages/around", get(dm_around))
}

/// What to look for. A number that is none is the usual one.
#[derive(Deserialize)]
struct SearchQuery {
    q: Option<String>,
    from: Option<String>,
    has: Option<String>,
    before: Option<String>,
    after: Option<String>,
    offset: Option<String>,
    limit: Option<String>,
}

impl From<SearchQuery> for Search {
    fn from(query: SearchQuery) -> Self {
        let number = |text: Option<String>| text.and_then(|text| text.parse().ok());
        Self {
            text: query.q,
            from: query.from,
            has: query.has.as_deref().and_then(Contained::parse),
            before: query.before,
            after: query.after,
            offset: number(query.offset).unwrap_or_default(),
            limit: number(query.limit),
        }
    }
}

async fn search_channel(
    State(server): State<Server>,
    caller: Caller,
    Id(id): Id<ConversationId>,
    Query(query): Query<SearchQuery>,
) -> Result<Json<FoundMessages>, Failed> {
    server.limits.search_messages(caller.id())?;
    Ok(Json(
        server
            .app
            .search_channel(caller.id(), id, query.into())
            .await?,
    ))
}

async fn search_dm(
    State(server): State<Server>,
    caller: Caller,
    Id(DmId(id)): Id<DmId>,
    Query(query): Query<SearchQuery>,
) -> Result<Json<FoundMessages>, Failed> {
    server.limits.search_messages(caller.id())?;
    Ok(Json(
        server.app.search_dm(caller.id(), id, query.into()).await?,
    ))
}

/// Which message, and how many together with it.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct AroundQuery {
    message_id: Option<String>,
    limit: Option<String>,
}

impl AroundQuery {
    fn message_id(&self) -> Result<MessageId, ErrorCode> {
        let id = self.message_id.as_deref().unwrap_or_default();
        id.parse().map_err(|_| ErrorCode::ValidationFailed)
    }

    fn limit(&self) -> Option<u32> {
        self.limit.as_deref()?.parse().ok()
    }
}

async fn channel_around(
    State(server): State<Server>,
    caller: Caller,
    Id(id): Id<ConversationId>,
    Query(query): Query<AroundQuery>,
) -> Result<Json<Vec<Message>>, Failed> {
    Ok(Json(
        server
            .app
            .channel_around(caller.id(), id, query.message_id()?, query.limit())
            .await?,
    ))
}

async fn dm_around(
    State(server): State<Server>,
    caller: Caller,
    Id(DmId(id)): Id<DmId>,
    Query(query): Query<AroundQuery>,
) -> Result<Json<Vec<Message>>, Failed> {
    Ok(Json(
        server
            .app
            .dm_around(caller.id(), id, query.message_id()?, query.limit())
            .await?,
    ))
}
