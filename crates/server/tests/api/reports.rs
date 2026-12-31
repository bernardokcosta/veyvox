//! What clients and browsers report, and what is kept of it.

use rstest::rstest;
use serde_json::{Value, json};

use crate::common::{TestServer, exchange, request};

const PATH: &str = "/api/diagnostics";

fn event() -> Value {
    json!({
        "event": "api-failed", "subsystem": "api", "level": "error", "status": 500,
        "route": "/api/channels/123/messages?q=secret", "message": "about alice",
    })
}

/// The records there are.
fn records(server: &TestServer) -> Vec<Value> {
    // Whatever was sent is in the queue, which is written in a moment.
    let directory = server.directory.path().join("diagnostics");
    let file = directory.join("diagnostics-000000000000000.jsonl");
    for _ in 0..100 {
        std::thread::sleep(std::time::Duration::from_millis(10));
        let text = std::fs::read_to_string(&file).unwrap_or_default();
        if text.ends_with('\n') {
            return text
                .lines()
                .map(|line| serde_json::from_str(line).unwrap())
                .collect();
        }
    }
    Vec::new()
}

#[tokio::test]
async fn a_report_is_kept_without_what_is_about_somebody() {
    let server = TestServer::start().await;

    let answer = server.post(PATH, &json!({ "events": [event()] })).await;

    assert_eq!((answer.status, answer.text.as_str()), (204, ""));
    let mut record = records(&server).remove(0);
    assert!(record["receivedAt"].take().is_i64());
    assert_eq!(
        record,
        json!({
            "receivedAt": null, "source": "client", "event": "api-failed", "subsystem": "api",
            "level": "error", "status": 500, "route": "/api/channels/:id/messages",
        })
    );
}

#[rstest]
#[case::nothing(json!({ "events": [] }))]
#[case::too_many(json!({ "events": vec![event(); 11] }))]
#[case::no_list(json!({ "events": 1 }))]
#[case::unknown(json!({ "events": [event(), { "event": "x" }] }))]
#[case::of_the_server(json!({ "events": [{ "event": "server-started", "subsystem": "server", "level": "info" }] }))]
#[case::too_long(json!({ "events": [event()], "more": "x".repeat(16_384) }))]
#[tokio::test]
async fn what_is_no_report_is_refused(#[case] body: Value) {
    let server = TestServer::start().await;

    let refused = server.post(PATH, &body).await;

    assert_eq!(refused.refusal(), (400, "validation_failed".to_owned()));
}

#[tokio::test]
async fn one_address_reports_only_so_often() {
    let server = TestServer::start_with(|config| config.disable_rate_limits = false).await;
    let body = json!({ "events": [event()] });

    for _ in 0..12 {
        assert_eq!(server.post(PATH, &body).await.status, 204);
    }

    let refused = server.post(PATH, &body).await;
    assert_eq!(refused.refusal(), (429, "rate_limited".to_owned()));
}

#[tokio::test]
async fn admins_see_how_the_log_is() {
    let server = TestServer::start().await;
    let (admin, other) = (server.person("alice").await, server.person("bob").await);
    server.post(PATH, &json!({ "events": [event()] })).await;
    let size = records(&server).len();
    assert_eq!(size, 1);

    let stats = admin.get("/api/admin/diagnostics").await.ok();

    let stats = &stats["diagnostics"];
    assert_eq!(stats["files"], 1);
    assert_eq!(stats["maxBytes"], 4_500_000_000_u64);
    assert_eq!(stats["dropped"], 0);
    assert_eq!(stats["writeFailures"], 0);
    assert_eq!(stats["available"], true);
    assert!(stats["bytes"].as_u64() > Some(0));

    let refused = other.get("/api/admin/diagnostics").await;
    assert_eq!(refused.refusal(), (403, "forbidden".to_owned()));
    let stranger = request(server.address, "GET", "/api/admin/diagnostics", None, None).await;
    assert_eq!(stranger.status, 401);
}

#[tokio::test]
async fn admins_see_what_went_wrong_and_how_often() {
    let server = TestServer::start().await;
    let (admin, other) = (server.person("alice").await, server.person("bob").await);
    let mut crash = json!({
        "event": "runtime-error", "subsystem": "app", "level": "error", "client": "desktop",
        "system": "windows-x86_64", "version": "1.19.0", "frames": ["app.rs:12:3", "gate.rs:7"],
    });
    server
        .post(PATH, &json!({ "events": [event(), event(), crash] }))
        .await;

    let path = "/api/admin/diagnostics/failures";
    let answer = admin.get(path).await.ok();

    let failures = answer["failures"].as_array().unwrap();
    let find = |event: &str| failures.iter().find(|it| it["event"] == event).unwrap();
    assert_eq!(find("api-failed")["count"], 2);
    let mut found = find("runtime-error").clone();
    for time in ["firstAt", "lastAt"] {
        assert!(found.as_object_mut().unwrap().remove(time).is_some());
    }
    crash["source"] = json!("client");
    crash["count"] = json!(1);
    assert_eq!(found, crash);

    let refused = other.get(path).await;
    assert_eq!(refused.refusal(), (403, "forbidden".to_owned()));
}

#[rstest]
#[case(
    "application/csp-report",
    r#"{"csp-report":{"violated-directive":"img-src 'self'"}}"#,
    Some("img-src")
)]
#[case(
    "application/reports+json",
    r#"[{"body":{"effectiveDirective":"font-src"}}]"#,
    Some("font-src")
)]
#[case("application/json", "{}", None)]
#[case("text/plain", "no report", None)]
#[tokio::test]
async fn a_browser_can_report_whatever_it_wants(
    #[case] kind: &str,
    #[case] body: &str,
    #[case] directive: Option<&str>,
) {
    let server = TestServer::start().await;

    let answer = send_violation(&server, kind, body).await;

    assert_eq!(answer, 204);
    let record = records(&server).remove(0);
    assert_eq!(record["event"], "csp-violation");
    assert_eq!(record["directive"].as_str(), directive);
}

#[tokio::test]
async fn a_report_without_an_end_is_all_right_but_not_read() {
    let server = TestServer::start().await;

    let answer = send_violation(&server, "application/csp-report", &"x".repeat(20_000)).await;

    assert_eq!(answer, 204);
}

async fn send_violation(server: &TestServer, kind: &str, body: &str) -> u16 {
    let request = format!(
        "POST /api/csp-report HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\
         Content-Type: {kind}\r\nContent-Length: {}\r\n\r\n{body}",
        body.len()
    );
    exchange(server.address, request.as_bytes()).await.status
}
