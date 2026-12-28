//! Channels and categories.

use axum::{
    Json, Router,
    extract::{Query, State},
    http::StatusCode,
    routing::{get, patch, post},
};
use serde::Deserialize;
use serde_json::{Value, json};
use veyvox_domain::ids::{CategoryId, ConversationId, SpaceId};
use veyvox_protocol::{Category, Channel};
use veyvox_services::channels::{
    CreateCategory, CreateChannel, EditCategory, EditChannel, NewLayout, Override, OverrideScope,
    SetOverride, Viewers,
};

use super::{Body, Caller, Done, Failed, Id};
use crate::Server;

pub(super) fn routes() -> Router<Server> {
    Router::new()
        .route("/spaces/{id}/channels", get(list).post(create))
        .route("/spaces/{id}/channel-layout", patch(change_layout))
        .route("/spaces/{id}/categories", post(create_category))
        .route("/channels/{id}", patch(edit).delete(delete))
        .route("/channels/{id}/viewers", get(viewers))
        .route("/channels/{id}/overrides/sync", post(sync))
        .route(
            "/categories/{id}",
            patch(edit_category).delete(delete_category),
        )
        .merge(overrides::<ConversationId>("channels"))
        .merge(overrides::<CategoryId>("categories"))
}

/// Channels and categories have overrides under the same paths.
fn overrides<T>(kind: &str) -> Router<Server>
where
    T: super::answer::Named + Into<OverrideScope> + 'static,
{
    Router::new()
        .route(
            &format!("/{kind}/{{id}}/overrides"),
            get(list_overrides::<T>).put(set_override::<T>),
        )
        .route(
            &format!("/{kind}/{{id}}/overrides/{{target_type}}/{{target_id}}"),
            axum::routing::delete(delete_override::<T>),
        )
}

async fn list(
    State(server): State<Server>,
    caller: Caller,
    Id(id): Id<SpaceId>,
) -> Result<Json<Vec<Channel>>, Failed> {
    Ok(Json(server.app.list_channels(caller.id(), id).await?))
}

async fn create(
    State(server): State<Server>,
    caller: Caller,
    Id(id): Id<SpaceId>,
    Body(request): Body<CreateChannel>,
) -> Result<(StatusCode, Json<Channel>), Failed> {
    let channel = server.app.create_channel(caller.id(), id, request).await?;
    Ok((StatusCode::CREATED, Json(channel)))
}

async fn edit(
    State(server): State<Server>,
    caller: Caller,
    Id(id): Id<ConversationId>,
    Body(request): Body<EditChannel>,
) -> Result<Json<Channel>, Failed> {
    Ok(Json(
        server.app.edit_channel(caller.id(), id, request).await?,
    ))
}

async fn delete(
    State(server): State<Server>,
    caller: Caller,
    Id(id): Id<ConversationId>,
) -> Result<Done, Failed> {
    server.app.delete_channel(caller.id(), id).await?;
    Ok(Done)
}

async fn viewers(
    State(server): State<Server>,
    caller: Caller,
    Id(id): Id<ConversationId>,
) -> Result<Json<Viewers>, Failed> {
    Ok(Json(server.app.channel_viewers(caller.id(), id)?))
}

async fn change_layout(
    State(server): State<Server>,
    caller: Caller,
    Id(id): Id<SpaceId>,
    Body(layout): Body<NewLayout>,
) -> Result<Done, Failed> {
    server.app.change_layout(caller.id(), id, layout).await?;
    Ok(Done)
}

async fn create_category(
    State(server): State<Server>,
    caller: Caller,
    Id(id): Id<SpaceId>,
    Body(request): Body<CreateCategory>,
) -> Result<(StatusCode, Json<Category>), Failed> {
    let category = server.app.create_category(caller.id(), id, request).await?;
    Ok((StatusCode::CREATED, Json(category)))
}

async fn edit_category(
    State(server): State<Server>,
    caller: Caller,
    Id(id): Id<CategoryId>,
    Body(request): Body<EditCategory>,
) -> Result<Json<Category>, Failed> {
    Ok(Json(
        server.app.edit_category(caller.id(), id, request).await?,
    ))
}

async fn delete_category(
    State(server): State<Server>,
    caller: Caller,
    Id(id): Id<CategoryId>,
) -> Result<Done, Failed> {
    server.app.delete_category(caller.id(), id).await?;
    Ok(Done)
}

async fn list_overrides<T: super::answer::Named + Into<OverrideScope>>(
    State(server): State<Server>,
    caller: Caller,
    Id(id): Id<T>,
) -> Result<Json<Vec<Override>>, Failed> {
    Ok(Json(
        server.app.list_overrides(caller.id(), id.into()).await?,
    ))
}

async fn set_override<T: super::answer::Named + Into<OverrideScope>>(
    State(server): State<Server>,
    caller: Caller,
    Id(id): Id<T>,
    Body(request): Body<SetOverride>,
) -> Result<Json<Value>, Failed> {
    let version = server
        .app
        .set_override(caller.id(), id.into(), request)
        .await?;
    Ok(changed(&version))
}

/// What the editor saw.
#[derive(Deserialize)]
struct Seen {
    version: Option<String>,
}

async fn delete_override<T: super::answer::Named + Into<OverrideScope>>(
    State(server): State<Server>,
    caller: Caller,
    axum::extract::Path((id, target_type, target_id)): axum::extract::Path<(
        String,
        String,
        String,
    )>,
    Query(seen): Query<Seen>,
) -> Result<Done, Failed> {
    let id: T = id.parse().map_err(|_| T::NOT_FOUND)?;
    server
        .app
        .delete_override(
            caller.id(),
            id.into(),
            (target_type, target_id),
            seen.version,
        )
        .await?;
    Ok(Done)
}

async fn sync(
    State(server): State<Server>,
    caller: Caller,
    Id(id): Id<ConversationId>,
    Body(seen): Body<Seen>,
) -> Result<Json<Value>, Failed> {
    let version = server
        .app
        .sync_overrides(caller.id(), id, seen.version)
        .await?;
    Ok(changed(&version))
}

fn changed(version: &str) -> Json<Value> {
    Json(json!({ "success": true, "version": version }))
}
