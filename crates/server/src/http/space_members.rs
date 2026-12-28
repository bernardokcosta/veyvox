//! `/api/spaces/:id`: who is in a space, their roles, and who may not come in.

use axum::{
    Json, Router,
    extract::{Path, State},
    http::StatusCode,
    routing::{delete, get, patch, post},
};
use serde::Deserialize;
use veyvox_domain::ids::{RoleId, SpaceId, UserId};
use veyvox_protocol::{ErrorCode, Member, Role};
use veyvox_services::spaces::{
    bans::{Ban, BanMember},
    members::{ChangeMember, RoleStep},
    roles::{ChangeRole, CreateRole},
};

use super::{Body, Caller, Done, Failed, Id, answer::Ids};
use crate::Server;

pub(super) fn routes() -> Router<Server> {
    Router::new()
        .route("/spaces/{id}/members", get(members))
        .route(
            "/spaces/{id}/members/{user}",
            patch(change_member).delete(leave_or_kick),
        )
        .route("/spaces/{id}/members/{user}/roles", post(give_role))
        .route(
            "/spaces/{id}/members/{user}/roles/{role}",
            delete(take_role),
        )
        .route("/spaces/{id}/roles", post(create_role))
        .route(
            "/spaces/{id}/roles/{role}",
            patch(change_role).delete(delete_role),
        )
        .route("/spaces/{id}/bans", get(bans).post(ban))
        .route("/spaces/{id}/bans/{user}", delete(unban))
}

async fn members(
    State(server): State<Server>,
    caller: Caller,
    Id(id): Id<SpaceId>,
) -> Result<Json<Vec<Member>>, Failed> {
    Ok(Json(server.app.list_members(caller.id(), id).await?))
}

async fn change_member(
    State(server): State<Server>,
    caller: Caller,
    Ids(space_id, user_id): Ids<SpaceId, UserId>,
    Body(change): Body<ChangeMember>,
) -> Result<Json<Member>, Failed> {
    Ok(Json(
        server
            .app
            .change_member(caller.id(), space_id, user_id, change)
            .await?,
    ))
}

async fn leave_or_kick(
    State(server): State<Server>,
    caller: Caller,
    Ids(space_id, user_id): Ids<SpaceId, UserId>,
) -> Result<Done, Failed> {
    server
        .app
        .leave_or_kick(caller.id(), space_id, user_id)
        .await?;
    Ok(Done)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct GiveRole {
    role_id: String,
}

async fn give_role(
    State(server): State<Server>,
    caller: Caller,
    Ids(space_id, user_id): Ids<SpaceId, UserId>,
    Body(request): Body<GiveRole>,
) -> Result<Done, Failed> {
    server
        .app
        .step_role(
            caller.id(),
            space_id,
            user_id,
            request.role_id,
            RoleStep::Give,
        )
        .await?;
    Ok(Done)
}

async fn take_role(
    State(server): State<Server>,
    caller: Caller,
    Path((space_id, user_id, role_id)): Path<(String, String, String)>,
) -> Result<Done, Failed> {
    let space_id = space_id.parse().map_err(|_| ErrorCode::SpaceNotFound)?;
    let user_id = user_id.parse().map_err(|_| ErrorCode::UserNotFound)?;
    server
        .app
        .step_role(caller.id(), space_id, user_id, role_id, RoleStep::Take)
        .await?;
    Ok(Done)
}

async fn create_role(
    State(server): State<Server>,
    caller: Caller,
    Id(id): Id<SpaceId>,
    Body(request): Body<CreateRole>,
) -> Result<(StatusCode, Json<Role>), Failed> {
    let role = server.app.create_role(caller.id(), id, request).await?;
    Ok((StatusCode::CREATED, Json(role)))
}

async fn change_role(
    State(server): State<Server>,
    caller: Caller,
    Ids(space_id, role_id): Ids<SpaceId, RoleId>,
    Body(change): Body<ChangeRole>,
) -> Result<Json<Role>, Failed> {
    Ok(Json(
        server
            .app
            .change_role(caller.id(), space_id, role_id, change)
            .await?,
    ))
}

async fn delete_role(
    State(server): State<Server>,
    caller: Caller,
    Ids(space_id, role_id): Ids<SpaceId, RoleId>,
) -> Result<Done, Failed> {
    server
        .app
        .delete_role(caller.id(), space_id, role_id)
        .await?;
    Ok(Done)
}

async fn bans(
    State(server): State<Server>,
    caller: Caller,
    Id(id): Id<SpaceId>,
) -> Result<Json<Vec<Ban>>, Failed> {
    Ok(Json(server.app.list_bans(caller.id(), id).await?))
}

async fn ban(
    State(server): State<Server>,
    caller: Caller,
    Id(id): Id<SpaceId>,
    Body(request): Body<BanMember>,
) -> Result<Done, Failed> {
    server.app.ban(caller.id(), id, request).await?;
    Ok(Done)
}

async fn unban(
    State(server): State<Server>,
    caller: Caller,
    Ids(space_id, user_id): Ids<SpaceId, UserId>,
) -> Result<Done, Failed> {
    server.app.unban(caller.id(), space_id, user_id).await?;
    Ok(Done)
}
