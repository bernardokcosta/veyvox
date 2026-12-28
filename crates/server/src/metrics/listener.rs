use axum::{
    Router,
    extract::State,
    http::{
        HeaderMap, StatusCode,
        header::{AUTHORIZATION, CACHE_CONTROL, CONTENT_TYPE, WWW_AUTHENTICATE},
    },
    response::{IntoResponse, Response},
    routing::get,
};
use subtle::ConstantTimeEq as _;
use tokio::{net::TcpListener, task};

use crate::Server;

const FORMAT: &str = "text/plain; version=0.0.4; charset=utf-8";

/// Answers whoever asks on `listener`, and may, until the program ends.
pub fn serve(server: &Server, listener: TcpListener) {
    let router = Router::new()
        .route("/metrics", get(numbers))
        .method_not_allowed_fallback(nothing)
        .fallback(nothing)
        .layer(axum::middleware::from_fn_with_state(server.clone(), guard))
        .with_state(server.clone());

    tokio::spawn(async move {
        if let Err(error) = axum::serve(listener, router).await {
            tracing::error!(%error, "metrics are no longer served");
        }
    });
}

/// Lets nobody in without the token, also not to learn what there is.
async fn guard(
    State(server): State<Server>,
    request: axum::extract::Request,
    next: axum::middleware::Next,
) -> Response {
    let token = server
        .config
        .metrics
        .as_ref()
        .and_then(|settings| settings.token.as_deref());
    if token.is_none_or(|token| is_known(request.headers(), token)) {
        next.run(request).await
    } else {
        let headers = [(WWW_AUTHENTICATE, "Bearer")];
        (StatusCode::UNAUTHORIZED, headers, "Unauthorized\n").into_response()
    }
}

fn is_known(headers: &HeaderMap, token: &str) -> bool {
    headers
        .get(AUTHORIZATION)
        .and_then(|header| header.as_bytes().strip_prefix(b"Bearer "))
        .is_some_and(|sent| sent.ct_eq(token.as_bytes()).into())
}

async fn numbers(State(server): State<Server>) -> Response {
    // It looks at files.
    let text = task::spawn_blocking(move || server.metrics.write(&server)).await;
    match text {
        Ok(text) => {
            let headers = [(CONTENT_TYPE, FORMAT), (CACHE_CONTROL, "no-store")];
            (headers, text).into_response()
        }
        Err(error) => {
            tracing::error!(%error, "the metrics cannot be written");
            (StatusCode::INTERNAL_SERVER_ERROR, "Scrape failed\n").into_response()
        }
    }
}

async fn nothing() -> Response {
    (StatusCode::NOT_FOUND, "Not found\n").into_response()
}
