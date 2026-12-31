//! The web client: files, and its page for every path that is none.

use std::path::Path;

use axum::{
    Router,
    extract::Request,
    http::{HeaderValue, header::CACHE_CONTROL},
    middleware::{self, Next},
    response::Response,
};
use tower_http::services::{ServeDir, ServeFile};

/// Names in here change with what is in the file.
const HASHED: &str = "/assets/";

/// Serves the built client in `directory`.
pub fn client(directory: &Path) -> Router {
    let files = ServeDir::new(directory)
        .precompressed_br()
        .precompressed_gzip()
        .fallback(
            ServeFile::new(directory.join("index.html"))
                .precompressed_br()
                .precompressed_gzip(),
        );

    Router::new()
        .fallback_service(files)
        .layer(middleware::from_fn(cache))
}

/// A hashed file never changes. Anything else is asked for again each time, and
/// answered with "not modified". It is `private` because what stands between the server and
/// the browser may keep it else, and say that it can be kept for hours.
async fn cache(request: Request, next: Next) -> Response {
    let is_hashed = request.uri().path().starts_with(HASHED);
    let mut response = next.run(request).await;

    let is_page = response
        .headers()
        .get("content-type")
        .is_some_and(|kind| kind.as_bytes().starts_with(b"text/html"));
    let policy = if is_hashed && !is_page && response.status().is_success() {
        "public, max-age=31536000, immutable"
    } else {
        "private, no-cache"
    };
    response
        .headers_mut()
        .insert(CACHE_CONTROL, HeaderValue::from_static(policy));
    response
}
