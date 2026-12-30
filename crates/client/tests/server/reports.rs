//! What goes wrong reaches whoever runs the server.

use std::time::Duration;

use axum::{Json, Router, extract::State, routing::post};
use serde_json::{Value, json};
use tokio::{net::TcpListener, sync::mpsc, time::timeout};
use veyvox_client::{api::Api, link::http_client};

/// Longer than a client gathers.
const PATIENCE: Duration = Duration::from_secs(15);

/// A server that knows nothing but reports.
async fn listen() -> (Api, mpsc::Receiver<Value>) {
    let (heard, reports) = mpsc::channel(1);
    let take = async |State(heard): State<mpsc::Sender<Value>>, Json(report): Json<Value>| {
        heard.send(report).await.unwrap();
    };
    let service = Router::new()
        .route("/api/diagnostics", post(take))
        .with_state(heard);
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, service).await });
    (
        Api::new(http_client().unwrap(), origin.parse().unwrap()),
        reports,
    )
}

#[tokio::test]
async fn failed_requests_are_reported_together() {
    let (api, mut reports) = listen().await;

    api.friends().await.unwrap_err();
    api.friends().await.unwrap_err();
    api.me().await.unwrap_err();

    let report = timeout(PATIENCE, reports.recv()).await.unwrap().unwrap();
    let events = report["events"].as_array().unwrap();
    let told: Vec<_> = events
        .iter()
        .map(|it| json!([it["event"], it["route"], it["status"], it["count"]]))
        .collect();
    assert_eq!(
        told,
        [
            json!(["api-failed", "/api/social/friends", 404, 2]),
            json!(["api-failed", "/api/users/@me", 404, 1]),
        ]
    );
}
