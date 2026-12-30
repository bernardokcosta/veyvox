//! `/api/users`: somebody's own account, and those of others.

use axum::{
    Json, Router,
    extract::State,
    routing::{get, post, put},
};
use serde::Deserialize;
use serde_json::{Value, json};
use veyvox_domain::ids::UserId;
use veyvox_protocol::{
    ChangeAccount, ChangePassword, DeleteAccount, SidebarDms, Terms, User,
    spaces::{ChangeLayout, Layout},
};
use veyvox_services::accounts::mutuals::Mutuals;

use super::{Body, Caller, Done, Failed, Id};
use crate::Server;

pub(super) fn routes() -> Router<Server> {
    Router::new()
        .route("/users/@me", get(own).patch(change).delete(delete))
        .route("/users/@me/verify-password", post(verify_password))
        .route("/users/@me/change-password", post(change_password))
        .route("/users/@me/terms", put(accept_terms))
        .route("/users/@me/space-layout", put(arrange_spaces))
        .route("/users/@me/sidebar-dms", put(arrange_dms))
        .route("/users/{id}", get(view))
        .route("/users/{id}/mutuals", get(mutuals))
}

async fn own(State(server): State<Server>, caller: Caller) -> Result<Json<User>, Failed> {
    Ok(Json(server.app.own_account(caller.id()).await?))
}

async fn change(
    State(server): State<Server>,
    caller: Caller,
    Body(request): Body<ChangeAccount>,
) -> Result<Json<User>, Failed> {
    Ok(Json(server.app.change_account(caller.id(), request).await?))
}

async fn delete(
    State(server): State<Server>,
    caller: Caller,
    Body(request): Body<DeleteAccount>,
) -> Result<Done, Failed> {
    server.app.delete_own_account(caller.id(), request).await?;
    Ok(Done)
}

async fn accept_terms(
    State(server): State<Server>,
    caller: Caller,
    Body(accepted): Body<Terms>,
) -> Result<Done, Failed> {
    server.app.accept_terms(caller.id(), accepted).await?;
    Ok(Done)
}

#[derive(Deserialize)]
struct Password {
    #[serde(default)]
    password: String,
}

async fn verify_password(
    State(server): State<Server>,
    caller: Caller,
    Body(request): Body<Password>,
) -> Result<Json<Value>, Failed> {
    let valid = server
        .app
        .is_password(caller.id(), request.password)
        .await?;
    Ok(Json(json!({ "valid": valid })))
}

async fn change_password(
    State(server): State<Server>,
    caller: Caller,
    Body(request): Body<ChangePassword>,
) -> Result<Json<Value>, Failed> {
    let token = server.app.change_password(caller.id(), request).await?;
    Ok(Json(json!({ "token": token })))
}

async fn arrange_spaces(
    State(server): State<Server>,
    caller: Caller,
    Body(request): Body<ChangeLayout>,
) -> Result<Json<Layout>, Failed> {
    Ok(Json(server.app.arrange_spaces(caller.id(), request).await?))
}

async fn arrange_dms(
    State(server): State<Server>,
    caller: Caller,
    Body(request): Body<SidebarDms>,
) -> Result<Json<SidebarDms>, Failed> {
    let dm_channel_ids = server
        .app
        .arrange_dms(caller.id(), request.dm_channel_ids)
        .await?;
    Ok(Json(SidebarDms { dm_channel_ids }))
}

async fn view(
    State(server): State<Server>,
    _: Caller,
    Id(id): Id<UserId>,
) -> Result<Json<User>, Failed> {
    Ok(Json(server.app.view_account(id).await?))
}

async fn mutuals(
    State(server): State<Server>,
    caller: Caller,
    Id(id): Id<UserId>,
) -> Result<Json<Mutuals>, Failed> {
    Ok(Json(server.app.mutuals(caller.id(), id).await?))
}
