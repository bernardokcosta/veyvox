//! `/api/settings` and `/api/instance`: what admins decided for everybody.

use axum::{Json, Router, extract::State, routing::get};
use veyvox_protocol::{
    InstanceInfo, ServerTerms,
    admin::{ChangeInstance, ChangeStreaming, InstanceSettings, StreamingLimits},
};

use super::{Body, Caller, Failed};
use crate::Server;

pub(super) fn routes() -> Router<Server> {
    Router::new()
        .route("/instance/info", get(info))
        .route("/instance/terms", get(terms))
        .route("/settings/instance", get(instance).patch(change_instance))
        .route(
            "/settings/streaming",
            get(streaming).patch(change_streaming),
        )
}

async fn info(State(server): State<Server>) -> Result<Json<InstanceInfo>, Failed> {
    Ok(Json(server.app.instance_info().await?))
}

async fn terms(State(server): State<Server>) -> Result<Json<ServerTerms>, Failed> {
    Ok(Json(server.app.server_terms().await?))
}

async fn instance(
    State(server): State<Server>,
    caller: Caller,
) -> Result<Json<InstanceSettings>, Failed> {
    Ok(Json(server.app.instance_settings(caller.id()).await?))
}

async fn change_instance(
    State(server): State<Server>,
    caller: Caller,
    Body(change): Body<ChangeInstance>,
) -> Result<Json<InstanceSettings>, Failed> {
    Ok(Json(server.app.change_instance(caller.id(), change).await?))
}

async fn streaming(
    State(server): State<Server>,
    _caller: Caller,
) -> Result<Json<StreamingLimits>, Failed> {
    Ok(Json(server.app.streaming_limits().await?))
}

async fn change_streaming(
    State(server): State<Server>,
    caller: Caller,
    Body(change): Body<ChangeStreaming>,
) -> Result<Json<StreamingLimits>, Failed> {
    Ok(Json(
        server.app.change_streaming(caller.id(), change).await?,
    ))
}
