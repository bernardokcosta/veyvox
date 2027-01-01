//! `/api/admin`: accounts, invites, and what runs here.

use axum::{
    Json, Router,
    extract::{Query, State},
    http::StatusCode,
    routing::{delete, get, patch, post},
};
use serde::Deserialize;
use serde_json::{Value, json};
use veyvox_domain::ids::{ItemId, UserId};
use veyvox_protocol::admin::{
    AccountPage, AccountQuery, AdminUser, ChangeInvite, InviteSummary, NewInvite, Reinstated,
    UpdateStatus,
};

use super::{Body, Caller, Done, Failed, Id};
use crate::Server;

pub(super) fn routes() -> Router<Server> {
    Router::new()
        .route("/admin/users", get(accounts))
        .route("/admin/users/{id}", delete(delete_account))
        .route("/admin/users/{id}/role", patch(change_role))
        .route("/admin/users/{id}/reset-password", post(reset_password))
        .route("/admin/invites", get(invites).post(create_invite))
        .route(
            "/admin/invites/{id}",
            patch(change_invite).delete(delete_invite),
        )
        .route("/admin/invites/{id}/revoke", post(revoke_invite))
        .route("/admin/invites/{id}/reinstate", post(reinstate_invite))
        .route("/admin/invites/{id}/redemptions", get(redemptions))
        .route("/admin/instance/update-status", get(update_status))
        .route("/admin/instance/update", post(start_update))
}

async fn accounts(
    State(server): State<Server>,
    caller: Caller,
    Query(query): Query<AccountQuery>,
) -> Result<Json<AccountPage>, Failed> {
    Ok(Json(server.app.list_accounts(caller.id(), query).await?))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Role {
    is_admin: bool,
}

async fn change_role(
    State(server): State<Server>,
    caller: Caller,
    Id(id): Id<UserId>,
    Body(role): Body<Role>,
) -> Result<Json<AdminUser>, Failed> {
    let changed = server.app.set_admin(caller.id(), id, role.is_admin).await?;
    Ok(Json(changed))
}

async fn reset_password(
    State(server): State<Server>,
    caller: Caller,
    Id(id): Id<UserId>,
) -> Result<Json<Value>, Failed> {
    let password = server.app.reset_password(caller.id(), id).await?;
    Ok(Json(json!({ "temporaryPassword": password })))
}

async fn delete_account(
    State(server): State<Server>,
    caller: Caller,
    Id(id): Id<UserId>,
) -> Result<Done, Failed> {
    server.app.delete_somebody(caller.id(), id).await?;
    Ok(Done)
}

#[derive(Deserialize)]
struct InvitesQuery {
    status: Option<String>,
}

async fn invites(
    State(server): State<Server>,
    caller: Caller,
    Query(query): Query<InvitesQuery>,
) -> Result<Json<Value>, Failed> {
    let archived = query.status.as_deref() == Some("archived");
    let invites = server.app.list_invites(caller.id(), archived).await?;
    Ok(Json(json!({ "invites": invites })))
}

async fn create_invite(
    State(server): State<Server>,
    caller: Caller,
    Body(new): Body<NewInvite>,
) -> Result<(StatusCode, Json<InviteSummary>), Failed> {
    let invite = server.app.create_invite(caller.id(), new).await?;
    Ok((StatusCode::CREATED, Json(invite)))
}

async fn change_invite(
    State(server): State<Server>,
    caller: Caller,
    Id(id): Id<ItemId>,
    Body(change): Body<ChangeInvite>,
) -> Result<Json<InviteSummary>, Failed> {
    let invite = server.app.change_invite(caller.id(), id, change).await?;
    Ok(Json(invite))
}

async fn revoke_invite(
    State(server): State<Server>,
    caller: Caller,
    Id(id): Id<ItemId>,
) -> Result<Json<Value>, Failed> {
    let invite = server.app.revoke_invite(caller.id(), id).await?;
    Ok(Json(json!({ "invite": invite })))
}

async fn reinstate_invite(
    State(server): State<Server>,
    caller: Caller,
    Id(id): Id<ItemId>,
    Body(change): Body<ChangeInvite>,
) -> Result<Json<Reinstated>, Failed> {
    let invite = server.app.reinstate_invite(caller.id(), id, change).await?;
    Ok(Json(invite))
}

async fn delete_invite(
    State(server): State<Server>,
    caller: Caller,
    Id(id): Id<ItemId>,
) -> Result<Done, Failed> {
    server.app.delete_invite(caller.id(), id).await?;
    Ok(Done)
}

async fn redemptions(
    State(server): State<Server>,
    caller: Caller,
    Id(id): Id<ItemId>,
) -> Result<Json<Value>, Failed> {
    let redemptions = server.app.list_redemptions(caller.id(), id).await?;
    Ok(Json(json!({ "redemptions": redemptions })))
}

#[derive(Deserialize)]
struct UpdateQuery {
    refresh: Option<String>,
}

async fn update_status(
    State(server): State<Server>,
    caller: Caller,
    Query(query): Query<UpdateQuery>,
) -> Result<Json<UpdateStatus>, Failed> {
    let again = query.refresh.as_deref() == Some("true");
    Ok(Json(server.app.update_status(caller.id(), again).await?))
}

async fn start_update(
    State(server): State<Server>,
    caller: Caller,
) -> Result<(StatusCode, Json<UpdateStatus>), Failed> {
    let status = server.app.start_update(caller.id()).await?;
    Ok((StatusCode::ACCEPTED, Json(status)))
}
