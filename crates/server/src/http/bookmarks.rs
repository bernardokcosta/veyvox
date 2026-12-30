//! `/api/bookmarks`.

use axum::{
    Json, Router,
    extract::{Path, Query, State},
    http::StatusCode,
    routing::{get, put},
};
use serde::Deserialize;
use veyvox_domain::ids::MessageId;
use veyvox_protocol::{Bookmark, BookmarkKind, BookmarkPage, ErrorCode};
use veyvox_services::{
    Result as ServiceResult,
    bookmarks::{BookmarkQuery, Saved},
};

use super::{Caller, Done, Failed};
use crate::Server;

pub(super) fn routes() -> Router<Server> {
    Router::new()
        .route("/bookmarks", get(list))
        .route("/bookmarks/keys", get(keys))
        .route("/bookmarks/{kind}/{message_id}", put(save).delete(delete))
}

#[derive(Deserialize)]
struct PageQuery {
    cursor: Option<String>,
    limit: Option<String>,
}

async fn list(
    State(server): State<Server>,
    caller: Caller,
    Query(query): Query<PageQuery>,
) -> Result<Json<BookmarkPage>, Failed> {
    let query = BookmarkQuery::parse(query.cursor.as_deref(), query.limit.as_deref())?;
    Ok(Json(server.app.bookmarks(caller.id(), query).await?))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", default)]
#[derive(Default)]
struct KeysQuery {
    kind: String,
    channel_id: String,
}

async fn keys(
    State(server): State<Server>,
    caller: Caller,
    Query(query): Query<KeysQuery>,
) -> Result<Json<Vec<MessageId>>, Failed> {
    let kind = kind_named(&query.kind)?;
    let id = query
        .channel_id
        .parse()
        .map_err(|_| ErrorCode::ValidationFailed)?;
    Ok(Json(
        server
            .app
            .bookmarked_messages(caller.id(), kind, id)
            .await?,
    ))
}

async fn save(
    State(server): State<Server>,
    caller: Caller,
    Path(path): Path<(String, String)>,
) -> Result<(StatusCode, Json<Bookmark>), Failed> {
    let (kind, message_id) = named(&path)?;
    let saved = server
        .app
        .save_bookmark(caller.id(), kind, message_id)
        .await?;
    Ok(match saved {
        Saved::Now(bookmark) => (StatusCode::CREATED, Json(*bookmark)),
        Saved::Before(bookmark) => (StatusCode::OK, Json(*bookmark)),
    })
}

async fn delete(
    State(server): State<Server>,
    caller: Caller,
    Path(path): Path<(String, String)>,
) -> Result<Done, Failed> {
    let (kind, message_id) = named(&path)?;
    server
        .app
        .delete_bookmark(caller.id(), kind, message_id)
        .await?;
    Ok(Done)
}

fn kind_named(name: &str) -> ServiceResult<BookmarkKind> {
    BookmarkKind::named(name).ok_or_else(|| ErrorCode::ValidationFailed.into())
}

fn named((kind, message_id): &(String, String)) -> ServiceResult<(BookmarkKind, MessageId)> {
    let kind = kind_named(kind)?;
    let message_id = message_id.parse().map_err(|_| ErrorCode::MessageNotFound)?;
    Ok((kind, message_id))
}
