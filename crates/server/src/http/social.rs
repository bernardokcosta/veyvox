//! `/api/social`: friends, requests to be some, and looking for people.

use std::{num::ParseIntError, str::FromStr};

use axum::{
    Json, Router,
    extract::{Query, State},
    http::StatusCode,
    routing::{delete, get, patch},
};
use serde::{Deserialize, Serialize};
use veyvox_domain::ids::{ItemId, UserId};
use veyvox_protocol::{ErrorCode, Friend, FriendRequest, RequestStatus, User};
use veyvox_services::social::people::{People, PeoplePage};

use super::{Body, Caller, Done, Failed, Id, answer::Named};
use crate::Server;

pub(super) fn routes() -> Router<Server> {
    Router::new()
        .route("/social/friends", get(friends))
        .route("/social/friends/{id}", delete(remove_friend))
        .route("/social/requests", get(requests).post(request))
        .route("/social/requests/{id}", patch(answer).delete(cancel))
        .route("/social/discover", get(discover))
        .route("/social/search", get(search))
}

/// The id of a friend request in a path.
struct RequestId(ItemId);

impl FromStr for RequestId {
    type Err = ParseIntError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        text.parse().map(Self)
    }
}

impl Named for RequestId {
    const NOT_FOUND: ErrorCode = ErrorCode::FriendRequestNotFound;
}

async fn friends(
    State(server): State<Server>,
    caller: Caller,
) -> Result<Json<Vec<Friend>>, Failed> {
    Ok(Json(server.app.list_friends(caller.id()).await?))
}

async fn remove_friend(
    State(server): State<Server>,
    caller: Caller,
    Id(id): Id<UserId>,
) -> Result<Done, Failed> {
    server.app.remove_friend(caller.id(), id).await?;
    Ok(Done)
}

async fn requests(
    State(server): State<Server>,
    caller: Caller,
) -> Result<Json<Vec<FriendRequest>>, Failed> {
    Ok(Json(server.app.list_friend_requests(caller.id()).await?))
}

#[derive(Deserialize)]
struct Ask {
    #[serde(default)]
    username: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Asked {
    success: bool,
    request_id: ItemId,
}

async fn request(
    State(server): State<Server>,
    caller: Caller,
    Body(ask): Body<Ask>,
) -> Result<(StatusCode, Json<Asked>), Failed> {
    let request_id = server
        .app
        .request_friend(caller.id(), &ask.username)
        .await?;
    let asked = Asked {
        success: true,
        request_id,
    };
    Ok((StatusCode::CREATED, Json(asked)))
}

#[derive(Deserialize)]
struct Answer {
    status: RequestStatus,
}

async fn answer(
    State(server): State<Server>,
    caller: Caller,
    Id(RequestId(id)): Id<RequestId>,
    Body(answer): Body<Answer>,
) -> Result<Done, Failed> {
    server
        .app
        .answer_friend_request(caller.id(), id, answer.status)
        .await?;
    Ok(Done)
}

async fn cancel(
    State(server): State<Server>,
    caller: Caller,
    Id(RequestId(id)): Id<RequestId>,
) -> Result<Done, Failed> {
    server.app.cancel_friend_request(caller.id(), id).await?;
    Ok(Done)
}

/// Whom to look for, and which of them.
#[derive(Deserialize)]
struct Search {
    #[serde(default)]
    q: String,
    limit: Option<String>,
    offset: Option<String>,
}

async fn discover(
    State(server): State<Server>,
    caller: Caller,
    Query(search): Query<Search>,
) -> Result<Json<People>, Failed> {
    server.limits.search_people(caller.id())?;
    let page = PeoplePage::parse(search.limit.as_deref(), search.offset.as_deref());
    let text = search.q.trim().to_owned();
    Ok(Json(
        server.app.discover_people(caller.id(), text, page).await?,
    ))
}

async fn search(
    State(server): State<Server>,
    caller: Caller,
    Query(search): Query<Search>,
) -> Result<Json<Vec<User>>, Failed> {
    server.limits.search_people(caller.id())?;
    Ok(Json(server.app.find_people(caller.id(), search.q).await?))
}
