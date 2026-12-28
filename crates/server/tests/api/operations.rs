//! What the operator has: numbers about the server and copies of its database.

use std::net::SocketAddr;

use rstest::rstest;
use serde_json::json;
use tokio::net::TcpListener;
use veyvox::{
    backups,
    metrics::{self, MetricsSettings},
};
use veyvox_store::{Options, Store, StoreError, backups::Reason};

use crate::common::{TestServer, exchange, request};

const TOKEN: &str = "0123456789abcdef0123456789abcdef";

/// A server that serves its metrics, and where.
async fn measured(token: Option<&str>) -> (TestServer, SocketAddr) {
    let token = token.map(str::to_owned);
    let server = TestServer::start_with(|config| {
        config.metrics = Some(MetricsSettings {
            host: [127, 0, 0, 1].into(),
            port: 0,
            token,
        });
    })
    .await;
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    metrics::serve(&server.server, listener);
    (server, address)
}

#[tokio::test]
async fn the_numbers_say_what_happened() {
    let (server, metrics) = measured(None).await;
    let alice = server.person("alice").await;
    let mut socket = alice.connect().await;
    socket.send(&json!({ "type": "ping" })).await;
    socket.wait_for("pong").await;
    socket.send(&json!({ "type": "an_invention" })).await;
    socket.wait_for("error").await;
    alice.get("/api/spaces/123").await;
    alice.get("/api/an/invention").await;
    request(server.address, "GET", "/an/invention", None, None).await;
    backups::make(&server.server.config, Reason::Manual)
        .await
        .unwrap();

    let answer = request(metrics, "GET", "/metrics", None, None).await;

    assert_eq!(answer.status, 200);
    let headers = answer.headers.to_lowercase();
    assert!(
        headers.contains("content-type: text/plain; version=0.0.4"),
        "{headers}"
    );
    assert!(headers.contains("cache-control: no-store"), "{headers}");
    for line in [
        "veyvox_ws_connections 1\n",
        "veyvox_ws_connected_users 1\n",
        "veyvox_ws_events_total{type=\"ping\"} 1\n",
        "_count{method=\"POST\",route=\"/api/auth/register\",status=\"2xx\"} 1\n",
        "_count{method=\"GET\",route=\"/api/spaces/:id\",status=\"4xx\"} 1\n",
        "_count{method=\"GET\",route=\"unmatched\",status=\"4xx\"} 1\n",
        "_count{method=\"GET\",route=\"static\",status=\"4xx\"} 1\n",
        "veyvox_db_writes_waiting 0\n",
        "veyvox_game_plugin_starts_total 0\n",
        "veyvox_game_plugin_crashes_total 0\n",
        "veyvox_media_workers_available 0\n",
        "veyvox_backup_last_size_bytes{reason=\"manual\"} ",
    ] {
        assert!(answer.text.contains(line), "no {line} in {}", answer.text);
    }
    assert!(!answer.text.contains("invention"), "{}", answer.text);
    assert!(!answer.text.contains("route=\"/ws\""), "{}", answer.text);
}

#[tokio::test]
async fn the_numbers_need_the_token_if_there_is_one() {
    let (_server, metrics) = measured(Some(TOKEN)).await;

    for path in ["/metrics", "/other"] {
        for token in [None, Some("wrong")] {
            let refused = request(metrics, "GET", path, token, None).await;
            assert_eq!(refused.status, 401);
            assert!(
                refused
                    .headers
                    .to_lowercase()
                    .contains("www-authenticate: bearer")
            );
        }
    }

    let answer = request(metrics, "GET", "/metrics", Some(TOKEN), None).await;
    assert_eq!(answer.status, 200);
}

#[rstest]
#[case("GET", "/")]
#[case("GET", "/api/health")]
#[case("POST", "/metrics")]
#[tokio::test]
async fn there_is_nothing_else_on_the_port_of_the_metrics(
    #[case] method: &str,
    #[case] path: &str,
) {
    let (_server, metrics) = measured(None).await;

    let answer = request(metrics, method, path, None, None).await;

    assert_eq!(answer.status, 404);
}

#[tokio::test]
async fn people_do_not_reach_the_metrics() {
    let (server, _) = measured(None).await;

    let request = b"GET /metrics HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n";
    let answer = exchange(server.address, request).await;

    assert!(!answer.text.contains("veyvox_"), "{}", answer.text);
}

#[tokio::test]
async fn a_backup_has_what_was_stored_while_the_server_goes_on() {
    let server = TestServer::start().await;
    server.person("alice").await;

    let (made, _) = tokio::join!(
        backups::make(&server.server.config, Reason::Scheduled),
        server.person("bob"),
    );

    let copy = Store::open(&made.unwrap(), &Options::default()).unwrap();
    let has_alice = copy
        .read(|connection| {
            let mut found = connection.prepare("SELECT 1 FROM users WHERE username = 'alice'")?;
            Ok::<_, StoreError>(found.exists([])?)
        })
        .await;
    assert!(has_alice.unwrap());
}
