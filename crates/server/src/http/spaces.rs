//! `/api/spaces`: the spaces themselves, coming in and asking to.

use axum::{
    Json, Router,
    extract::{Path, Query, State},
    http::StatusCode,
    routing::{get, patch, post},
};
use serde::{Deserialize, Serialize};
use veyvox_domain::ids::{ItemId, SpaceId};
use veyvox_protocol::{FullSpace, JoinRequest, Space};
use veyvox_services::spaces::{
    create::CreateSpace,
    invites::{InvitePreview, JoinSpace},
    join_requests::{AskToJoin, Decide, JoinRequests},
    settings::{ChangeSpace, TransferSpace},
};

use super::{Body, Caller, Done, Failed, Id, Visitor, answer::Ids};
use crate::Server;

pub(super) fn routes() -> Router<Server> {
    Router::new()
        .route("/spaces", get(list).post(create))
        .route("/spaces/join", post(join))
        .route("/spaces/invite/{code}/preview", get(preview))
        .route("/spaces/{id}", get(open).patch(change).delete(delete))
        .route("/spaces/{id}/invite", post(invite))
        .route("/spaces/{id}/join", post(join_this))
        .route("/spaces/{id}/transfer-ownership", patch(transfer))
        .route("/spaces/{id}/request-join", post(ask))
        .route("/spaces/{id}/join-requests", get(requests))
        .route("/spaces/{id}/join-requests/{request}", patch(decide))
        .route("/users/@me/join-requests", get(own_requests))
}

async fn list(State(server): State<Server>, caller: Caller) -> Result<Json<Vec<Space>>, Failed> {
    Ok(Json(server.app.list_spaces(caller.id()).await?))
}

async fn create(
    State(server): State<Server>,
    caller: Caller,
    Body(request): Body<CreateSpace>,
) -> Result<(StatusCode, Json<Space>), Failed> {
    Ok((
        StatusCode::CREATED,
        Json(server.app.create_space(caller.id(), request).await?),
    ))
}

async fn open(
    State(server): State<Server>,
    caller: Caller,
    Id(id): Id<SpaceId>,
) -> Result<Json<FullSpace>, Failed> {
    Ok(Json(server.app.open_space(caller.id(), id).await?))
}

async fn change(
    State(server): State<Server>,
    caller: Caller,
    Id(id): Id<SpaceId>,
    Body(change): Body<ChangeSpace>,
) -> Result<Json<Space>, Failed> {
    Ok(Json(
        server.app.change_space(caller.id(), id, change).await?,
    ))
}

async fn delete(
    State(server): State<Server>,
    caller: Caller,
    Id(id): Id<SpaceId>,
) -> Result<Done, Failed> {
    server.app.delete_space(caller.id(), id).await?;
    Ok(Done)
}

async fn transfer(
    State(server): State<Server>,
    caller: Caller,
    Id(id): Id<SpaceId>,
    Body(request): Body<TransferSpace>,
) -> Result<Json<Space>, Failed> {
    Ok(Json(
        server.app.transfer_space(caller.id(), id, request).await?,
    ))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Invite {
    invite_code: String,
}

async fn invite(
    State(server): State<Server>,
    caller: Caller,
    Id(id): Id<SpaceId>,
) -> Result<Json<Invite>, Failed> {
    let invite_code = server.app.invite_code(caller.id(), id).await?;
    Ok(Json(Invite { invite_code }))
}

async fn preview(
    State(server): State<Server>,
    Visitor(_): Visitor,
    Path(code): Path<String>,
) -> Result<Json<InvitePreview>, Failed> {
    Ok(Json(server.app.preview_invite(code).await?))
}

async fn join(
    State(server): State<Server>,
    caller: Caller,
    Body(request): Body<JoinSpace>,
) -> Result<Json<Space>, Failed> {
    Ok(Json(
        server.app.join_space(caller.id(), None, request).await?,
    ))
}

async fn join_this(
    State(server): State<Server>,
    caller: Caller,
    Id(id): Id<SpaceId>,
    Body(request): Body<JoinSpace>,
) -> Result<Json<Space>, Failed> {
    Ok(Json(
        server
            .app
            .join_space(caller.id(), Some(id), request)
            .await?,
    ))
}

async fn ask(
    State(server): State<Server>,
    caller: Caller,
    Id(id): Id<SpaceId>,
    Body(request): Body<AskToJoin>,
) -> Result<(StatusCode, Json<JoinRequest>), Failed> {
    let request = server.app.ask_to_join(caller.id(), id, request).await?;
    Ok((StatusCode::CREATED, Json(request)))
}

/// Which requests to join.
#[derive(Deserialize)]
struct ByStatus {
    status: Option<String>,
}

async fn requests(
    State(server): State<Server>,
    caller: Caller,
    Id(id): Id<SpaceId>,
    Query(query): Query<ByStatus>,
) -> Result<Json<JoinRequests>, Failed> {
    Ok(Json(
        server
            .app
            .list_join_requests(caller.id(), id, query.status.as_deref())
            .await?,
    ))
}

async fn own_requests(
    State(server): State<Server>,
    caller: Caller,
    Query(query): Query<ByStatus>,
) -> Result<Json<JoinRequests>, Failed> {
    Ok(Json(
        server
            .app
            .own_join_requests(caller.id(), query.status.as_deref())
            .await?,
    ))
}

async fn decide(
    State(server): State<Server>,
    caller: Caller,
    Ids(space_id, id): Ids<SpaceId, ItemId>,
    Body(request): Body<Decide>,
) -> Result<Json<JoinRequest>, Failed> {
    Ok(Json(
        server
            .app
            .decide_join_request(caller.id(), space_id, id, request.action)
            .await?,
    ))
}
