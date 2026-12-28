//! The HTTP API and the web client.

mod administration;
pub(crate) mod answer;
mod auth;
mod bookmarks;
mod bots;
mod caller;
mod channels;
pub mod client_address;
mod commands;
mod dms;
mod files;
mod game_icons;
mod game_pages;
mod games;
mod headers;
pub mod limits;
mod messages;
mod notification_settings;
mod observe;
mod pictures;
mod pins;
mod previews;
mod push;
mod reactions;
mod reports;
mod search;
mod settings;
mod social;
mod soundboard;
mod space_members;
mod spaces;
mod stickers;
mod storage;
mod users;
mod web;
mod webhooks;

use axum::{
    Json, Router,
    extract::DefaultBodyLimit,
    middleware,
    routing::{any, get},
};
use serde_json::json;
use tower_http::{CompressionLevel, compression::CompressionLayer};
use veyvox_protocol::ErrorCode;
use veyvox_services::clock;

pub(crate) use self::{
    answer::{Body, Done, Failed, Id},
    caller::{Caller, Visitor},
};
use crate::{Server, play, ws};

/// The largest JSON body.
const MAX_BODY: usize = 1024 * 1024;

/// Every path of the server.
pub fn router(server: Server) -> Router {
    let api = Router::new()
        .route("/health", get(health))
        .merge(administration::routes())
        .merge(auth::routes())
        .merge(bookmarks::routes())
        .merge(bots::routes())
        .merge(channels::routes())
        .merge(commands::routes())
        .merge(dms::routes())
        .merge(messages::routes())
        .merge(notification_settings::routes())
        .merge(pins::routes())
        .merge(push::routes())
        .merge(reactions::routes())
        .merge(search::routes())
        .merge(social::routes())
        .merge(space_members::routes())
        .merge(reports::routes())
        .merge(settings::routes())
        .merge(game_icons::routes())
        .merge(games::routes())
        .merge(previews::routes())
        .merge(soundboard::routes())
        .merge(spaces::routes())
        .merge(stickers::routes())
        .merge(storage::routes())
        .merge(users::routes())
        .merge(webhooks::routes())
        .fallback(|| async { Failed::from(ErrorCode::NotFound) })
        .layer(DefaultBodyLimit::max(MAX_BODY))
        .layer(CompressionLayer::new().quality(CompressionLevel::Fastest))
        // After it: a compressed file cannot be asked for in parts.
        .merge(files::routes())
        .merge(stickers::asset_routes())
        .merge(game_icons::asset_routes())
        .merge(game_pages::routes())
        .route("/play", any(play::relay));

    Router::new()
        .nest("/api", api)
        .route("/ws", any(ws::connect))
        .fallback_service(web::client(&server.config.web))
        .layer(middleware::from_fn_with_state(
            server.clone(),
            limits::admit,
        ))
        .layer(middleware::from_fn_with_state(
            server.clone(),
            observe::observe,
        ))
        .layer(middleware::from_fn(headers::secure))
        .layer(headers::cors())
        .with_state(server)
}

async fn health() -> Json<serde_json::Value> {
    Json(json!({ "status": "ok", "timestamp": clock::now() }))
}
