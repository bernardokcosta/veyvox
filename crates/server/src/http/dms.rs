//! `/api/dm`: conversations between people, and their groups.

use std::{num::ParseIntError, str::FromStr};

use axum::{
    Json, Router,
    extract::{Query, State},
    http::StatusCode,
    routing::{delete, get, patch, post},
};
use serde::Deserialize;
use veyvox_domain::ids::{ConversationId, MessageId, UserId};
use veyvox_protocol::{CreateMessage, DmChannel, ErrorCode, Message};
use veyvox_services::dms::{
    group::{ChangeGroup, CreateGroup, GroupLook},
    invite::{InviteToSpace, SentInvite},
};

use super::{
    Body, Caller, Done, Failed, Id,
    answer::{Ids, Named},
    messages::{Edit, PageQuery, answer_sent},
};
use crate::Server;

pub(super) fn routes() -> Router<Server> {
    Router::new()
        .route("/dm", get(list).post(open))
        .route("/dm/group", post(create_group))
        .route("/dm/space-invite", post(invite_to_space))
        .route("/dm/{id}", patch(change_group).delete(close))
        .route("/dm/{id}/members", post(add_member).delete(leave))
        .route("/dm/{id}/members/{user_id}", delete(remove_member))
        .route("/dm/{id}/transfer", post(transfer))
        .route("/dm/{id}/messages", get(history).post(send))
        .route(
            "/dm/messages/{id}",
            patch(edit_message).delete(delete_message),
        )
}

/// The id of a direct conversation in a path. One that is no number is told apart
/// from a channel that is not there.
pub(super) struct DmId(pub(super) ConversationId);

impl FromStr for DmId {
    type Err = ParseIntError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        text.parse().map(Self)
    }
}

impl Named for DmId {
    const NOT_FOUND: ErrorCode = ErrorCode::DmNotFound;
}

/// Somebody named in a body.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Target {
    #[serde(default)]
    user_id: Option<UserId>,
}

async fn list(
    State(server): State<Server>,
    caller: Caller,
) -> Result<Json<Vec<DmChannel>>, Failed> {
    Ok(Json(server.app.list_dms(caller.id()).await?))
}

async fn open(
    State(server): State<Server>,
    caller: Caller,
    Body(request): Body<Target>,
) -> Result<(StatusCode, Json<DmChannel>), Failed> {
    let other = request.user_id.ok_or(ErrorCode::DmTargetRequired)?;
    let opened = server.app.open_dm(caller.id(), other).await?;
    let status = if opened.is_new {
        StatusCode::CREATED
    } else {
        StatusCode::OK
    };
    Ok((status, Json(opened.channel)))
}

async fn create_group(
    State(server): State<Server>,
    caller: Caller,
    Body(request): Body<CreateGroup>,
) -> Result<(StatusCode, Json<DmChannel>), Failed> {
    let group = server.app.create_group(caller.id(), request).await?;
    Ok((StatusCode::CREATED, Json(group)))
}

async fn invite_to_space(
    State(server): State<Server>,
    caller: Caller,
    Body(request): Body<InviteToSpace>,
) -> Result<Json<SentInvite>, Failed> {
    server.limits.invite(caller.id())?;
    Ok(Json(
        server.app.invite_to_space(caller.id(), request).await?,
    ))
}

async fn change_group(
    State(server): State<Server>,
    caller: Caller,
    Id(DmId(id)): Id<DmId>,
    Body(request): Body<ChangeGroup>,
) -> Result<Json<GroupLook>, Failed> {
    Ok(Json(
        server.app.change_group(caller.id(), id, request).await?,
    ))
}

async fn close(
    State(server): State<Server>,
    caller: Caller,
    Id(DmId(id)): Id<DmId>,
) -> Result<Done, Failed> {
    server.app.close_dm(caller.id(), id).await?;
    Ok(Done)
}

async fn add_member(
    State(server): State<Server>,
    caller: Caller,
    Id(DmId(id)): Id<DmId>,
    Body(request): Body<Target>,
) -> Result<Json<DmChannel>, Failed> {
    let added = request.user_id.ok_or(ErrorCode::DmTargetRequired)?;
    Ok(Json(server.app.add_to_group(caller.id(), id, added).await?))
}

async fn leave(
    State(server): State<Server>,
    caller: Caller,
    Id(DmId(id)): Id<DmId>,
) -> Result<Done, Failed> {
    server.app.leave_group(caller.id(), id).await?;
    Ok(Done)
}

async fn remove_member(
    State(server): State<Server>,
    caller: Caller,
    Ids(DmId(id), removed): Ids<DmId, UserId>,
) -> Result<Done, Failed> {
    server
        .app
        .remove_from_group(caller.id(), id, removed)
        .await?;
    Ok(Done)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Transfer {
    #[serde(default)]
    new_owner_id: Option<UserId>,
}

async fn transfer(
    State(server): State<Server>,
    caller: Caller,
    Id(DmId(id)): Id<DmId>,
    Body(request): Body<Transfer>,
) -> Result<Done, Failed> {
    let new_owner = request.new_owner_id.ok_or(ErrorCode::NewOwnerRequired)?;
    server
        .app
        .transfer_group(caller.id(), id, new_owner)
        .await?;
    Ok(Done)
}

async fn history(
    State(server): State<Server>,
    caller: Caller,
    Id(DmId(id)): Id<DmId>,
    Query(query): Query<PageQuery>,
) -> Result<Json<Vec<Message>>, Failed> {
    let messages = server
        .app
        .dm_history(caller.id(), id, query.page()?)
        .await?;
    Ok(Json(messages))
}

async fn send(
    State(server): State<Server>,
    caller: Caller,
    Id(DmId(id)): Id<DmId>,
    Body(request): Body<CreateMessage>,
) -> Result<(StatusCode, Json<Message>), Failed> {
    let sent = server.app.send_dm(caller.id(), id, request).await?;
    Ok(answer_sent(sent))
}

async fn edit_message(
    State(server): State<Server>,
    caller: Caller,
    Id(id): Id<MessageId>,
    Body(request): Body<Edit>,
) -> Result<Json<Message>, Failed> {
    Ok(Json(
        server
            .app
            .edit_dm_message(caller.id(), id, &request.content)
            .await?,
    ))
}

async fn delete_message(
    State(server): State<Server>,
    caller: Caller,
    Id(id): Id<MessageId>,
) -> Result<Done, Failed> {
    server.app.delete_dm_message(caller.id(), id).await?;
    Ok(Done)
}
