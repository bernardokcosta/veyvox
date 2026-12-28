//! Headers of every answer.

use axum::{
    extract::Request,
    http::{HeaderName, HeaderValue, Method, header},
    middleware::Next,
    response::Response,
};
use tower_http::cors::{AllowHeaders, Any, CorsLayer};

/// What the web client may load and from where. Pictures and media of link previews
/// come from anywhere; scripts only from here.
const CONTENT_POLICY: &str = "default-src 'self'; script-src 'self' 'wasm-unsafe-eval'; \
    style-src 'self' 'unsafe-inline'; img-src 'self' data: blob: https: http:; \
    media-src 'self' data: blob: https: http:; font-src 'self' data:; \
    connect-src 'self' https: http: wss: ws: blob: data:; worker-src 'self' blob:; child-src 'self' blob:; \
    frame-src 'self' https://www.youtube-nocookie.com https://player.vimeo.com https://open.spotify.com; \
    manifest-src 'self'; object-src 'none'; base-uri 'self'; form-action 'self'; frame-ancestors 'none'; \
    report-uri /api/csp-report; report-to csp";

const SECURITY: [(HeaderName, HeaderValue); 10] = [
    (
        HeaderName::from_static("cross-origin-opener-policy"),
        HeaderValue::from_static("same-origin"),
    ),
    (
        HeaderName::from_static("cross-origin-resource-policy"),
        HeaderValue::from_static("cross-origin"),
    ),
    (
        HeaderName::from_static("origin-agent-cluster"),
        HeaderValue::from_static("?1"),
    ),
    (
        header::REFERRER_POLICY,
        HeaderValue::from_static("strict-origin-when-cross-origin"),
    ),
    (
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    ),
    (
        header::X_DNS_PREFETCH_CONTROL,
        HeaderValue::from_static("off"),
    ),
    (
        HeaderName::from_static("x-download-options"),
        HeaderValue::from_static("noopen"),
    ),
    (header::X_FRAME_OPTIONS, HeaderValue::from_static("DENY")),
    (
        HeaderName::from_static("x-permitted-cross-domain-policies"),
        HeaderValue::from_static("none"),
    ),
    (header::X_XSS_PROTECTION, HeaderValue::from_static("0")),
];

/// Adds the headers that protect whoever opens an answer in a browser. An answer that
/// has a policy of its own, such as a file somebody uploaded, keeps it.
pub async fn secure(request: Request, next: Next) -> Response {
    let mut response = next.run(request).await;
    let headers = response.headers_mut();

    for (name, value) in SECURITY {
        headers.entry(name).or_insert(value);
    }
    if !headers.contains_key(header::CONTENT_SECURITY_POLICY) {
        headers.insert(
            header::CONTENT_SECURITY_POLICY,
            HeaderValue::from_static(CONTENT_POLICY),
        );
        headers.insert(
            "reporting-endpoints",
            HeaderValue::from_static("csp=\"/api/csp-report\""),
        );
    }
    response
}

/// Lets pages of other origins, such as a client on another host, ask. They cannot do
/// so with somebody's sign-in: that is in a header, never in a cookie.
pub fn cors() -> CorsLayer {
    const EXPOSED: [&str; 10] = [
        "retry-after",
        "location",
        "tus-resumable",
        "tus-version",
        "tus-extension",
        "tus-max-size",
        "upload-offset",
        "upload-length",
        "upload-metadata",
        "upload-expires",
    ];

    CorsLayer::new()
        .allow_origin(Any)
        .allow_methods([
            Method::GET,
            Method::POST,
            Method::PUT,
            Method::PATCH,
            Method::DELETE,
            Method::OPTIONS,
            Method::HEAD,
        ])
        .allow_headers(AllowHeaders::mirror_request())
        .expose_headers(EXPOSED.map(HeaderName::from_static))
}

#[cfg(test)]
mod tests {
    use veyvox_services::embeds::PLAYERS;

    use super::CONTENT_POLICY;

    #[test]
    fn the_client_may_show_the_players_of_links() {
        let frames = CONTENT_POLICY
            .split(';')
            .find(|part| part.trim().starts_with("frame-src"))
            .unwrap();

        for player in PLAYERS {
            assert!(frames.contains(player), "{player}");
        }
    }
}
