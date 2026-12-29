//! `/api/bots`: what people do with their bots, and with those of others in the spaces
//! they manage.

use std::{convert::Infallible, num::ParseIntError, str::FromStr};

use axum::{
    Json, Router,
    extract::{Query, State},
    http::StatusCode,
    routing::{delete, get, patch, post},
};
use serde::Deserialize;
use serde_json::{Value, json};
use veyvox_domain::ids::{SpaceId, UserId};
use veyvox_protocol::{
    ErrorCode,
    bots::{AddBot, BotTokens, ChangeBot, FoundBots, NewBot, NewBotToken},
};

use super::{
    Body, Caller, Done, Failed, Id,
    answer::{Ids, MaybeBody, Named},
};
use crate::Server;

pub(super) fn routes() -> Router<Server> {
    Router::new()
        .route("/bots", get(list).post(create))
        .route("/bots/search", get(search))
        .route("/bots/{id}", patch(change).delete(remove))
        .route("/bots/{id}/spaces", get(list_spaces).post(add_to_space))
        .route("/bots/{id}/spaces/{space_id}", delete(take_out_of_space))
        .route("/bots/{id}/token", post(reset_tokens))
        .route("/bots/{id}/tokens", get(list_tokens).post(create_token))
        .route("/bots/{id}/tokens/{token_id}", delete(delete_token))
}

/// The account of a bot.
struct BotId(UserId);

impl FromStr for BotId {
    type Err = ParseIntError;

    fn from_str(text: &str) -> Result<Self, ParseIntError> {
        text.parse().map(Self)
    }
}

impl Named for BotId {
    const NOT_FOUND: ErrorCode = ErrorCode::BotNotFound;
}

struct TokenId(String);

impl FromStr for TokenId {
    type Err = Infallible;

    fn from_str(text: &str) -> Result<Self, Infallible> {
        Ok(Self(text.to_owned()))
    }
}

impl Named for TokenId {
    const NOT_FOUND: ErrorCode = ErrorCode::BotTokenNotFound;
}

async fn list(State(server): State<Server>, caller: Caller) -> Result<Json<Value>, Failed> {
    let bots = server.app.bots(caller.id()).await?;
    Ok(Json(json!({ "bots": bots })))
}

#[derive(Deserialize)]
struct Search {
    #[serde(default)]
    q: String,
}

async fn search(
    State(server): State<Server>,
    caller: Caller,
    Query(search): Query<Search>,
) -> Result<Json<FoundBots>, Failed> {
    let bots = server.app.search_bots(caller.id(), &search.q).await?;
    Ok(Json(FoundBots { bots }))
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Creation {
    name: String,
}

async fn create(
    State(server): State<Server>,
    caller: Caller,
    Body(request): Body<Creation>,
) -> Result<(StatusCode, Json<NewBot>), Failed> {
    let made = server.app.create_bot(caller.id(), &request.name).await?;
    Ok((StatusCode::CREATED, Json(made)))
}

async fn change(
    State(server): State<Server>,
    caller: Caller,
    Id(BotId(id)): Id<BotId>,
    Body(request): Body<ChangeBot>,
) -> Result<Json<Value>, Failed> {
    let bot = server.app.change_bot(caller.id(), id, request).await?;
    Ok(Json(json!({ "bot": bot })))
}

async fn remove(
    State(server): State<Server>,
    caller: Caller,
    Id(BotId(id)): Id<BotId>,
) -> Result<Done, Failed> {
    server.app.delete_bot(caller.id(), id).await?;
    Ok(Done)
}

async fn list_spaces(
    State(server): State<Server>,
    caller: Caller,
    Id(BotId(id)): Id<BotId>,
) -> Result<Json<Value>, Failed> {
    let spaces = server.app.bot_spaces(caller.id(), id).await?;
    Ok(Json(json!({ "spaces": spaces })))
}

async fn add_to_space(
    State(server): State<Server>,
    caller: Caller,
    Id(BotId(id)): Id<BotId>,
    Body(request): Body<AddBot>,
) -> Result<Done, Failed> {
    server.app.add_bot(caller.id(), id, request).await?;
    Ok(Done)
}

async fn take_out_of_space(
    State(server): State<Server>,
    caller: Caller,
    Ids(BotId(id), space_id): Ids<BotId, SpaceId>,
) -> Result<Done, Failed> {
    server.app.remove_bot(caller.id(), id, space_id).await?;
    Ok(Done)
}

async fn reset_tokens(
    State(server): State<Server>,
    caller: Caller,
    Id(BotId(id)): Id<BotId>,
) -> Result<Json<Value>, Failed> {
    let token = server.app.reset_bot_tokens(caller.id(), id).await?;
    Ok(Json(json!({ "token": token })))
}

async fn list_tokens(
    State(server): State<Server>,
    caller: Caller,
    Id(BotId(id)): Id<BotId>,
) -> Result<Json<BotTokens>, Failed> {
    Ok(Json(server.app.bot_tokens(caller.id(), id).await?))
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct TokenCreation {
    name: Option<String>,
}

async fn create_token(
    State(server): State<Server>,
    caller: Caller,
    Id(BotId(id)): Id<BotId>,
    MaybeBody(request): MaybeBody<TokenCreation>,
) -> Result<(StatusCode, Json<NewBotToken>), Failed> {
    let made = server
        .app
        .create_bot_token(caller.id(), id, request.name)
        .await?;
    Ok((StatusCode::CREATED, Json(made)))
}

async fn delete_token(
    State(server): State<Server>,
    caller: Caller,
    Ids(BotId(id), TokenId(token_id)): Ids<BotId, TokenId>,
) -> Result<Done, Failed> {
    server
        .app
        .delete_bot_token(caller.id(), id, token_id)
        .await?;
    Ok(Done)
}
