//! `/api/auth`: signing up and in.

use axum::{
    Json, Router,
    extract::{Query, State},
    http::StatusCode,
    routing::{get, post},
};
use serde::Deserialize;
use veyvox_protocol::{AuthResponse, LoginRequest, RegisterRequest};
use veyvox_services::accounts::{InviteAnswer, NameAnswer};

use super::{Body, Failed, Visitor};
use crate::Server;

pub(super) fn routes() -> Router<Server> {
    Router::new()
        .route("/auth/register", post(register))
        .route("/auth/login", post(login))
        .route("/auth/check-username", get(check_username))
        .route("/auth/check-invite", get(check_invite))
}

async fn register(
    State(server): State<Server>,
    Visitor(client): Visitor,
    Body(request): Body<RegisterRequest>,
) -> Result<(StatusCode, Json<AuthResponse>), Failed> {
    server.limits.sign_up(client)?;
    Ok((
        StatusCode::CREATED,
        Json(server.app.sign_up(request).await?),
    ))
}

async fn login(
    State(server): State<Server>,
    Visitor(client): Visitor,
    Body(request): Body<LoginRequest>,
) -> Result<Json<AuthResponse>, Failed> {
    server.limits.sign_in(client)?;
    Ok(Json(
        server.app.sign_in(request, &client.to_string()).await?,
    ))
}

#[derive(Deserialize)]
struct NameQuery {
    #[serde(default)]
    username: String,
}

async fn check_username(
    State(server): State<Server>,
    Visitor(client): Visitor,
    Query(query): Query<NameQuery>,
) -> Result<Json<NameAnswer>, Failed> {
    server.limits.lookup(client)?;
    Ok(Json(server.app.check_name(&query.username).await?))
}

#[derive(Deserialize)]
struct InviteQuery {
    #[serde(default)]
    token: String,
}

async fn check_invite(
    State(server): State<Server>,
    Visitor(client): Visitor,
    Query(query): Query<InviteQuery>,
) -> Result<Json<InviteAnswer>, Failed> {
    server.limits.lookup(client)?;
    Ok(Json(server.app.check_invite(query.token).await?))
}
