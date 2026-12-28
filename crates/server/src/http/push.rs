//! Browsers that want to be notified while no client is open.

use axum::{
    Json, Router,
    extract::State,
    http::StatusCode,
    routing::{get, put},
};
use serde_json::{Value, json};

use super::{Body, Caller, Failed, answer::MaybeBody};
use crate::Server;

pub(super) fn routes() -> Router<Server> {
    Router::new()
        .route("/push/config", get(config))
        .route("/push/subscriptions", put(register).delete(forget))
}

async fn config(State(server): State<Server>, _caller: Caller) -> Result<Json<Value>, Failed> {
    let key = server.app.push_key().await?;
    Ok(Json(json!({ "publicKey": key })))
}

async fn register(
    State(server): State<Server>,
    caller: Caller,
    Body(browser): Body<Value>,
) -> Result<StatusCode, Failed> {
    server.app.register_browser(&caller.0, &browser).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn forget(
    State(server): State<Server>,
    caller: Caller,
    MaybeBody(browser): MaybeBody<Value>,
) -> Result<StatusCode, Failed> {
    server.app.forget_browser(caller.id(), &browser).await?;
    Ok(StatusCode::NO_CONTENT)
}
