//! Icons of the games people play.

use axum::{
    Json, Router,
    extract::{Path, Request, State},
    response::Response,
    routing::{get, post},
};
use serde::Deserialize;
use veyvox_protocol::ErrorCode;
use veyvox_services::game_icons::{GameIcon, MAX_GAME_ICON};

use super::{Failed, files, pictures, stickers::asset_id};
use crate::Server;

pub fn routes() -> Router<Server> {
    Router::new().route("/game-icons", post(upload))
}

/// The icons, which are files.
pub fn asset_routes() -> Router<Server> {
    Router::new().route("/game-icons/assets/{name}", get(serve))
}

#[derive(Deserialize)]
struct Upload {
    image: String,
}

/// `POST /api/game-icons`.
async fn upload(State(server): State<Server>, request: Request) -> Result<Json<GameIcon>, Failed> {
    let (mut parts, body) = request.into_parts();
    let user_id = pictures::sender(&mut parts, &server).await?;
    let upload: Upload = pictures::read(body, MAX_GAME_ICON).await?;
    Ok(Json(
        server.app.upload_game_icon(user_id, upload.image).await?,
    ))
}

/// `GET /api/game-icons/assets/:id.webp`: the icon, for whoever has the address.
async fn serve(
    State(server): State<Server>,
    Path(name): Path<String>,
    request: Request,
) -> Result<Response, Failed> {
    let id = asset_id(&name).ok_or(ErrorCode::GameIconNotFound)?;
    let path = server.app.game_icon_file(id).await?;
    files::serve(request, &path, "image/webp").await
}
