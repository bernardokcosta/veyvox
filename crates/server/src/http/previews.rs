//! What links lead to, and moving pictures from elsewhere.

use axum::{
    Json, Router,
    extract::{Query, State},
    http::{HeaderName, HeaderValue, header::CACHE_CONTROL},
    routing::get,
};
use serde::Deserialize;
use serde_json::{Value, json};
use veyvox_protocol::ErrorCode;
use veyvox_services::{
    Failure,
    gifs::{GifAvailability, GifPage, GifQuestion},
};

use super::{Caller, Failed};
use crate::Server;

pub fn routes() -> Router<Server> {
    Router::new()
        .route("/utils/metadata", get(metadata))
        .route("/gif/enabled", get(gif_availability))
        .route("/gif/trending", get(trending_gifs))
        .route("/gif/search", get(search_gifs))
}

#[derive(Deserialize)]
struct Link {
    #[serde(default)]
    url: String,
}

/// `GET /api/utils/metadata`: what a link leads to, `{}` if that cannot be found out.
async fn metadata(
    State(server): State<Server>,
    caller: Caller,
    Query(link): Query<Link>,
) -> Result<Json<Value>, Failed> {
    if link.url.is_empty() {
        return Err(ErrorCode::ValidationFailed.into());
    }

    let metadata = server.app.link_metadata(caller.id(), link.url).await?;
    let answer = metadata.map_or(Ok(json!({})), serde_json::to_value);
    Ok(Json(answer.map_err(|error| {
        Failure::Broken(format!("an answer cannot be written: {error}"))
    })?))
}

/// `GET /api/gif/enabled`: which searches there are. The answer can have a key in it.
async fn gif_availability(
    State(server): State<Server>,
    _: Caller,
) -> Result<([(HeaderName, HeaderValue); 1], Json<GifAvailability>), Failed> {
    let availability = server.app.gif_availability().await?;
    let headers = [(CACHE_CONTROL, HeaderValue::from_static("no-store"))];
    Ok((headers, Json(availability)))
}

#[derive(Deserialize)]
struct GifQuery {
    q: Option<String>,
    limit: Option<String>,
    pos: Option<String>,
}

impl GifQuery {
    /// Numbers that are none count as not given, as they always did.
    fn question(self, words: Option<String>) -> GifQuestion {
        let number = |text: Option<String>| text.and_then(|text| text.trim().parse().ok());
        GifQuestion {
            words,
            count: number(self.limit).filter(|count| *count > 0),
            page: number(self.pos),
        }
    }
}

/// `GET /api/gif/trending`.
async fn trending_gifs(
    State(server): State<Server>,
    caller: Caller,
    Query(query): Query<GifQuery>,
) -> Result<Json<GifPage>, Failed> {
    let question = query.question(None);
    Ok(Json(server.app.find_gifs(caller.id(), question).await?))
}

/// `GET /api/gif/search`.
async fn search_gifs(
    State(server): State<Server>,
    caller: Caller,
    Query(mut query): Query<GifQuery>,
) -> Result<Json<GifPage>, Failed> {
    let words = query.q.take().unwrap_or_default();
    let question = query.question(Some(words));
    Ok(Json(server.app.find_gifs(caller.id(), question).await?))
}
