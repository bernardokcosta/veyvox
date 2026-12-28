//! How requests go, for the operator.

use std::time::{Duration, Instant};

use axum::{
    extract::{MatchedPath, Request, State},
    middleware::Next,
    response::Response,
};

use crate::{
    Server,
    diagnostics::{Event, Source},
};

/// Whoever waits this long wonders what is wrong.
const SLOW: Duration = Duration::from_secs(1);

/// Notes how long a request took and how it ended. Its path is the one in the code,
/// never the one somebody sent.
pub async fn observe(State(server): State<Server>, request: Request, next: Next) -> Response {
    let method = request.method().clone();
    let route = match request.extensions().get::<MatchedPath>() {
        Some(path) => with_colons(path.as_str()),
        None if request.uri().path().starts_with("/api/") => "unmatched".to_owned(),
        None => "static".to_owned(),
    };
    let started = Instant::now();

    let response = next.run(request).await;

    let (duration, status) = (started.elapsed(), response.status());
    // That one begins a connection, and is over at once whatever happens on it.
    if route != "/ws" {
        server
            .metrics
            .count_request(&method, &route, status, duration);
    }
    if status.is_server_error() || duration >= SLOW {
        let milliseconds = i64::try_from(duration.as_millis()).unwrap_or(i64::MAX);
        let event = Event::answered(method.as_str(), &route, status.as_u16(), milliseconds);
        server.diagnostics.record(Source::Server, &event);
    }
    response
}

/// `/spaces/{id}` as `/spaces/:id`, which is how routes were always written in the logs.
fn with_colons(path: &str) -> String {
    path.replace("{*", ":").replace('{', ":").replace('}', "")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_route_is_written_as_it_always_was() {
        assert_eq!(
            with_colons("/api/spaces/{id}/members/{user}"),
            "/api/spaces/:id/members/:user"
        );
        assert_eq!(with_colons("/api/files/{*rest}"), "/api/files/:rest");
    }
}
