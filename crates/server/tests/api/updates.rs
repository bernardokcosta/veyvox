//! Whether admins learn that there is a newer version, and get it.

use std::{
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
};

use axum::{Router, http::StatusCode, routing::get};
use rstest::rstest;
use serde_json::{Value, json};
use tokio::net::TcpListener;
use veyvox_protocol::admin::Channel;

use crate::{
    common::{Person, TestServer},
    voice::{Scene, join},
};

const PATH: &str = "/api/admin/instance/update-status";
const UPDATE: &str = "/api/admin/instance/update";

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

/// An instance with version 2.0.0 that asks `github`.
async fn server_of(github: &GitHub, check: bool) -> TestServer {
    let newest = github.address.clone();
    TestServer::start_with(|config| {
        let release = &mut config.settings.release;
        "2.0.0".clone_into(&mut release.version);
        release.channel = Channel::Prebuilt;
        release.check = check;
        release.newest = newest;
    })
    .await
}

/// The same, and its admin.
async fn started(github: &GitHub, check: bool) -> (TestServer, Person) {
    let server = server_of(github, check).await;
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
            "automatic": true,
            "updater": { "state": "missing", "version": null, "reason": null, "at": null },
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

/// As GitHub describes them: with everything about each of the files.
#[tokio::test]
async fn a_long_list_of_releases_is_read() {
    let file = json!({ "name": "veyvox.zip", "uploader": "x".repeat(2_000) });
    let releases = (1..=20).map(|number| {
        let tag = format!("v2.1.0-beta-{number}");
        json!({ "tag_name": tag, "prerelease": true, "assets": vec![&file; 25] })
    });
    let list = Value::from_iter(releases).to_string();
    assert!(list.len() > 1_000_000);
    let list = GitHub::answering(StatusCode::OK, list).await;
    let server = TestServer::start_with(|config| {
        let release = &mut config.settings.release;
        "2.1.0-beta-1".clone_into(&mut release.version);
        release.all.clone_from(&list.address);
    })
    .await;
    let admin = server.person("alice").await;

    let status = admin.get(PATH).await.ok();

    assert_eq!(status["latest"]["version"], "2.1.0-beta-20");
}

#[tokio::test]
async fn an_answer_without_an_end_is_not_read() {
    let github = GitHub::answering(StatusCode::OK, " ".repeat(5 * 1024 * 1024)).await;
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

#[rstest]
#[case::not_for_everybody("2.0.0", "up-to-date")]
#[case::for_those_who_have_one("2.1.0-beta-1", "update-available")]
#[tokio::test]
async fn a_version_that_is_not_finished_is_for_those_who_run_such_a_one(
    #[case] current: &str,
    #[case] state: &str,
) {
    let early = json!([{ "tag_name": "v2.1.0-beta-2", "prerelease": true }]);
    let github = GitHub::with_release("v2.0.0").await;
    let list = GitHub::answering(StatusCode::OK, early.to_string()).await;
    let server = TestServer::start_with(|config| {
        let release = &mut config.settings.release;
        current.clone_into(&mut release.version);
        release.newest.clone_from(&github.address);
        release.all.clone_from(&list.address);
    })
    .await;
    let admin = server.person("alice").await;

    assert_eq!(admin.get(PATH).await.ok()["state"], state);
}

/// Puts the notes of an updater that waits beside a server. The paths are of the request to
/// it and of what it says.
fn with_updater(server: &TestServer) -> (PathBuf, PathBuf) {
    let settings = &server.app.settings;
    let updater = &settings.release.updater;
    std::fs::create_dir_all(updater).unwrap();
    let status = updater.join("status.json");
    std::fs::write(&status, r#"{"state":"ready","at":1}"#).unwrap();
    (settings.data.join("update-request"), status)
}

/// An instance with version 2.0.0, for which there is 2.1.0, and beside it the updater, of
/// which only the notes are there.
struct Updated {
    server: TestServer,
    admin: Person,
    request: PathBuf,
    status: PathBuf,
}

impl Updated {
    async fn start() -> Self {
        let github = GitHub::with_release("v2.1.0").await;
        let (server, admin) = started(&github, true).await;
        let (request, status) = with_updater(&server);
        Self {
            server,
            admin,
            request,
            status,
        }
    }

    fn updater_says(&self, status: &Value) {
        std::fs::write(&self.status, status.to_string()).unwrap();
    }

    async fn updater(&self) -> Value {
        self.admin.get(PATH).await.ok()["updater"].clone()
    }
}

#[tokio::test]
async fn an_admin_starts_an_update_and_sees_how_it_goes() {
    let it = Updated::start().await;

    let answer = it.admin.post(UPDATE, &json!({})).await;

    assert_eq!(answer.status, 202);
    assert_eq!(answer.json()["updater"]["state"], "requested");
    assert_eq!(answer.json()["updater"]["version"], "2.1.0");
    assert!(it.request.exists());
    assert_eq!(
        it.admin.post(UPDATE, &json!({})).await.refusal(),
        (409, "update_running".to_owned())
    );

    std::fs::remove_file(&it.request).unwrap();
    it.updater_says(&json!({ "state": "failed", "reason": "unhealthy", "at": 2 }));

    let updater = it.updater().await;
    assert_eq!(updater["state"], "failed");
    assert_eq!(updater["reason"], "unhealthy");
    assert_eq!(
        it.admin.post(UPDATE, &json!({})).await.status,
        202,
        "somebody who asks may try again"
    );
}

#[tokio::test]
async fn an_update_is_refused_where_it_cannot_work() {
    let github = GitHub::with_release("v2.0.0").await;
    let (server, admin) = started(&github, true).await;
    let bob = server.person("bob").await;

    assert_eq!(
        bob.post(UPDATE, &json!({})).await.refusal(),
        (403, "forbidden".to_owned())
    );
    assert_eq!(
        admin.post(UPDATE, &json!({})).await.refusal(),
        (409, "updater_missing".to_owned())
    );

    with_updater(&server);
    assert_eq!(
        admin.post(UPDATE, &json!({})).await.refusal(),
        (409, "update_not_needed".to_owned())
    );
}

#[tokio::test]
async fn a_newer_version_is_installed_by_itself_once() {
    let it = Updated::start().await;

    it.server.app.update_by_itself().await.unwrap();

    assert!(it.request.exists());
    assert_eq!(it.updater().await["version"], "2.1.0");

    std::fs::remove_file(&it.request).unwrap();
    it.updater_says(&json!({ "state": "failed", "reason": "unhealthy", "at": 2 }));
    it.server.app.update_by_itself().await.unwrap();
    assert!(!it.request.exists(), "it did not work here");
}

#[tokio::test]
async fn an_update_waits_until_nobody_is_in_a_call() {
    let github = GitHub::with_release("v2.1.0").await;
    let server = server_of(&github, true).await;
    let (request, _) = with_updater(&server);
    let scene = Scene::on(server).await;
    let mut bob = scene.bob.connect().await;

    join(&mut bob, &scene.channel).await;
    bob.wait_for("voice_state_update").await;
    scene.server.app.update_by_itself().await.unwrap();
    assert!(!request.exists());

    bob.send(&json!({ "type": "voice_leave" })).await;
    bob.wait_for("voice_state_update").await;
    scene.server.app.update_by_itself().await.unwrap();
    assert!(request.exists());
}

#[tokio::test]
async fn nothing_is_installed_by_itself_where_admins_do_not_want_it() {
    let it = Updated::start().await;
    let settings = "/api/settings/instance";
    assert_eq!(it.admin.get(settings).await.ok()["autoUpdate"], true);

    let change = json!({ "autoUpdate": false });
    let changed = it.admin.patch(settings, &change).await.ok();
    it.server.app.update_by_itself().await.unwrap();

    assert_eq!(changed["autoUpdate"], false);
    assert_eq!(it.admin.get(PATH).await.ok()["automatic"], false);
    assert!(!it.request.exists());
}

#[tokio::test]
async fn github_is_left_alone_where_nothing_can_be_installed() {
    let github = GitHub::with_release("v2.1.0").await;
    let (server, _admin) = started(&github, true).await;

    server.app.update_by_itself().await.unwrap();

    assert_eq!(github.asked(), 0);
}
