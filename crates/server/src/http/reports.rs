//! `/api/diagnostics` and `/api/csp-report`: what clients and browsers report about
//! themselves. Anybody can, because much of it happens before somebody signs in.

use std::io;

use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, Request, State},
    http::{StatusCode, header::USER_AGENT},
    routing::{get, post},
};
use futures_util::StreamExt as _;
use serde::Deserialize;
use serde_json::{Value, json};
use veyvox_protocol::{ErrorCode, admin::KnownFailures};
use veyvox_services::Failure;

use super::{Body, Caller, Failed, Visitor};
use crate::{
    Server,
    diagnostics::{Event, REPORTS, Source},
};

const MAX_EVENTS: usize = 10;
/// The largest report. What a browser sends beyond that is not read.
const MAX_REPORT: usize = 16_384;
/// The longest text in the log about one report.
const MAX_LOGGED: usize = 4096;

pub(super) fn routes() -> Router<Server> {
    Router::new()
        .route(
            "/diagnostics",
            post(report).layer(DefaultBodyLimit::max(MAX_REPORT)),
        )
        .route("/csp-report", post(report_violation))
        .route("/admin/diagnostics", get(stats))
        .route("/admin/diagnostics/failures", get(failures))
}

#[derive(Deserialize)]
struct Report {
    events: Vec<Value>,
}

async fn report(
    State(server): State<Server>,
    Visitor(client): Visitor,
    Body(report): Body<Report>,
) -> Result<StatusCode, Failed> {
    server.limits.report(client)?;
    let events: Option<Vec<_>> = report.events.iter().map(Event::reported).collect();
    let events = events
        .filter(|events| (1..=MAX_EVENTS).contains(&events.len()))
        .ok_or(ErrorCode::ValidationFailed)?;

    let bytes = report
        .events
        .iter()
        .map(|event| event.to_string().len())
        .sum();
    server.diagnostics.admit(bytes)?;
    for event in &events {
        server.diagnostics.record(Source::Client, event);
    }
    Ok(StatusCode::NO_CONTENT)
}

/// Whatever the browser sends is all right: it would only try again.
async fn report_violation(
    State(server): State<Server>,
    Visitor(client): Visitor,
    request: Request,
) -> Result<StatusCode, Failed> {
    server.limits.violation(client)?;

    let agent = request.headers().get(USER_AGENT).cloned();
    let body = beginning(request).await;
    let violation: Option<Value> = serde_json::from_slice(&body).ok();
    let directive = violation.as_ref().and_then(directive);
    server
        .diagnostics
        .record(Source::Server, &Event::violated(directive));

    let text = violation.map_or_else(
        || format!("unparseable: {}", String::from_utf8_lossy(&body)),
        |violation| violation.to_string(),
    );
    let text: String = text.chars().take(MAX_LOGGED).collect();
    // Written with escapes, so that nobody can add lines to the log.
    tracing::warn!(target: REPORTS, csp = ?text, ?agent, "a browser refused something");
    Ok(StatusCode::NO_CONTENT)
}

/// The first bytes of a body, which say what a long report is about.
async fn beginning(request: Request) -> Vec<u8> {
    let mut body = Vec::new();
    let mut chunks = request.into_body().into_data_stream();
    while let Some(Ok(chunk)) = chunks.next().await {
        let room = MAX_REPORT - body.len();
        body.extend(chunk.iter().take(room));
        if body.len() == MAX_REPORT {
            break;
        }
    }
    body
}

/// The rule that was broken, in either of the two shapes browsers use.
fn directive(violation: &Value) -> Option<&str> {
    let details = violation
        .get("csp-report")
        .or_else(|| violation.get(0)?.get("body"))?;
    [
        "effectiveDirective",
        "effective-directive",
        "violated-directive",
    ]
    .iter()
    .find_map(|name| details.get(name)?.as_str())
}

async fn stats(State(server): State<Server>, caller: Caller) -> Result<Json<Value>, Failed> {
    server.app.require_admin(caller.id())?;
    Ok(Json(json!({ "diagnostics": server.diagnostics.stats() })))
}

/// What went wrong lately, for whoever wants to do something about it.
async fn failures(
    State(server): State<Server>,
    caller: Caller,
) -> Result<Json<KnownFailures>, Failed> {
    server.app.require_admin(caller.id())?;
    let diagnostics = server.diagnostics.clone();
    let known = tokio::task::spawn_blocking(move || diagnostics.failures()).await;
    let known = known
        .map_err(io::Error::other)
        .flatten()
        .map_err(|error| Failure::Broken(format!("the log cannot be read: {error}")))?;
    Ok(Json(known))
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    #[rstest]
    #[case(json!({ "csp-report": { "violated-directive": "img-src 'self'" } }), Some("img-src 'self'"))]
    #[case(json!([{ "type": "csp-violation", "body": { "effectiveDirective": "font-src" } }]), Some("font-src"))]
    #[case(json!([]), None)]
    #[case(json!("text"), None)]
    fn the_broken_rule_is_found(#[case] violation: Value, #[case] expected: Option<&str>) {
        assert_eq!(directive(&violation), expected);
    }
}
