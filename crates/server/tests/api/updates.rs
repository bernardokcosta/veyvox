//! Whether admins learn that there is a newer version.

use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

use axum::{Router, http::StatusCode, routing::get};
use rstest::rstest;
use serde_json::{Value, json};
use tokio::net::TcpListener;
use veyvox_services::instance::updates::Channel;

use crate::common::{Person, TestServer};

const PATH: &str = "/api/admin/instance/update-status";

/// Something that answers like GitHub, and counts how often.
struct GitHub {
    address: String,
    asked: Arc<AtomicUsize>,
}

impl GitHub {
    async fn answering(status: StatusCode, body: String) -> Self {
        let asked = Arc::new(AtomicUsize::new(0));
        let count = asked.clone();
        let answer = move || {
            count.fetch_add(1, Ordering::Relaxed);
            async move {
                // Long enough for others to ask meanwhile.
                tokio::time::sleep(std::time::Duration::from_millis(50)).await;
                (status, [("location", "/elsewhere")], body)
            }
        };

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = format!("http://{}/latest", listener.local_addr().unwrap());
        let service = Router::new().route("/latest", get(answer));
        tokio::spawn(async move { axum::serve(listener, service).await });
        Self { address, asked }
    }

    async fn with_release(tag: &str) -> Self {
        let release = json!({
            "tag_name": tag,
            "html_url": format!("https://github.com/bernardokcosta/veyvox/releases/tag/{tag}"),
            "published_at": "2026-09-03T11:00:00Z",
        });
        Self::answering(StatusCode::OK, release.to_string()).await
    }

    fn asked(&self) -> usize {
        self.asked.load(Ordering::Relaxed)
    }
}

/// An instance with version 2.0.0 that asks `github`, and its admin.
async fn started(github: &GitHub, check: bool) -> (TestServer, Person) {
    let newest = github.address.clone();
    let server = TestServer::start_with(|config| {
        let release = &mut config.settings.release;
        "2.0.0".clone_into(&mut release.version);
        release.channel = Channel::Prebuilt;
        release.check = check;
        release.newest = newest;
    })
    .await;
    let admin = server.person("alice").await;
    (server, admin)
}

#[rstest]
#[case("v2.1.0", "update-available")]
#[case("v2.0.0", "up-to-date")]
#[tokio::test]
async fn admins_learn_how_this_version_compares(#[case] tag: &str, #[case] state: &str) {
    let github = GitHub::with_release(tag).await;
    let (_server, admin) = started(&github, true).await;

    let status = admin.get(PATH).await.ok();

    assert!(status["checkedAt"].is_i64());
    assert_eq!(
        status,
        json!({
            "current": { "version": "2.0.0", "commit": null },
            "latest": {
                "version": tag.trim_start_matches('v'),
                "url": format!("https://github.com/bernardokcosta/veyvox/releases/tag/{tag}"),
                "publishedAt": "2026-09-03T11:00:00Z",
            },
            "state": state,
            "checkedAt": status["checkedAt"],
            "checkEnabled": true,
            "reason": null,
            "channel": "prebuilt",
        })
    );
}

#[rstest]
#[case::too_often(StatusCode::FORBIDDEN, "", "rate-limited")]
#[case::far_too_often(StatusCode::TOO_MANY_REQUESTS, "", "rate-limited")]
#[case::broken(StatusCode::BAD_GATEWAY, "", "unreachable")]
#[case::elsewhere(StatusCode::FOUND, "", "unreachable")]
#[case::no_release(StatusCode::OK, "<html>", "unparseable")]
#[tokio::test]
async fn not_knowing_is_an_answer(
    #[case] status: StatusCode,
    #[case] body: &str,
    #[case] reason: &str,
) {
    let github = GitHub::answering(status, body.to_owned()).await;
    let (_server, admin) = started(&github, true).await;

    let status = admin.get(PATH).await.ok();
    admin.get(PATH).await.ok();

    assert_eq!(status["latest"], Value::Null);
    assert_eq!(status["state"], "unknown");
    assert_eq!(status["reason"], reason);
    assert_eq!(github.asked(), 1, "it is left alone for a while");
}

#[tokio::test]
async fn an_answer_without_an_end_is_not_read() {
    let github = GitHub::answering(StatusCode::OK, " ".repeat(600 * 1024)).await;
    let (_server, admin) = started(&github, true).await;

    assert_eq!(admin.get(PATH).await.ok()["reason"], "unparseable");
}

#[tokio::test]
async fn github_is_asked_again_only_on_demand_and_once_for_everybody() {
    let github = GitHub::with_release("v2.1.0").await;
    let (_server, admin) = started(&github, true).await;

    admin.get(PATH).await.ok();
    admin.get(PATH).await.ok();
    assert_eq!(github.asked(), 1);

    let again = format!("{PATH}?refresh=true");
    let (first, second) = tokio::join!(admin.get(&again), admin.get(&again));
    first.ok();
    second.ok();
    assert_eq!(github.asked(), 2);
}

#[tokio::test]
async fn an_operator_who_does_not_want_to_ask_is_obeyed() {
    let github = GitHub::with_release("v2.1.0").await;
    let (_server, admin) = started(&github, false).await;

    let status = admin.get(&format!("{PATH}?refresh=true")).await.ok();

    assert_eq!(status["current"]["version"], "2.0.0");
    assert_eq!(status["checkEnabled"], false);
    assert_eq!(status["reason"], "disabled");
    assert_eq!(status["checkedAt"], Value::Null);
    assert_eq!(github.asked(), 0);
}

/// Installing one from inside of the container would need root on the host.
#[tokio::test]
async fn there_is_no_way_to_start_an_update() {
    let github = GitHub::with_release("v2.1.0").await;
    let (_server, admin) = started(&github, true).await;

    let refused = admin.post(PATH, &json!({})).await;

    assert!((404..=405).contains(&refused.status));
}
