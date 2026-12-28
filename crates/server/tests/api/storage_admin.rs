//! What admins see of the files there are, and what they can do about them.

use rstest::rstest;
use serde_json::{Value, json};

use crate::common::{Answer, Person, TestServer, request};

const ROUTES: [(&str, &str); 7] = [
    ("GET", "stats"),
    ("GET", "orphans"),
    ("GET", "disk"),
    ("POST", "disk/sweep"),
    ("POST", "cleanup"),
    ("POST", "cleanup-media"),
    ("POST", "cleanup-tus"),
];

/// A server with a file nobody knows, from two hours ago.
async fn started() -> (TestServer, Person) {
    let server = TestServer::start().await;
    let admin = server.person("alice").await;

    let uploads = server.directory.path().join("uploads");
    std::fs::create_dir_all(&uploads).unwrap();
    let file = std::fs::File::create(uploads.join("stray.png")).unwrap();
    file.set_len(100).unwrap();
    let past = std::time::SystemTime::now() - std::time::Duration::from_hours(2);
    file.set_modified(past).unwrap();
    (server, admin)
}

async fn send(person: &Person, method: &str, route: &str, body: Value) -> Answer {
    let body = (method == "POST").then_some(body);
    request(
        person.address,
        method,
        &format!("/api/admin/storage/{route}"),
        Some(&person.token),
        body.as_ref(),
    )
    .await
}

#[tokio::test]
async fn only_admins_look_after_the_files() {
    let (server, _) = started().await;
    let bob = server.person("bob").await;

    for (method, route) in ROUTES {
        let body = json!({ "maxAgeDays": 1 });
        let refused = send(&bob, method, route, body.clone()).await;
        assert_eq!(refused.refusal(), (403, "forbidden".to_owned()), "{route}");

        let stranger = Person {
            token: "wrong".to_owned(),
            ..bob.clone()
        };
        assert_eq!(send(&stranger, method, route, body).await.status, 401);
    }
    let stray = server.directory.path().join("uploads/stray.png");
    assert!(stray.exists());
}

#[tokio::test]
async fn a_file_nobody_knows_is_shown_and_deleted_on_demand() {
    let (server, admin) = started().await;
    let stray = server.directory.path().join("uploads/stray.png");

    let stats = send(&admin, "GET", "stats", json!({})).await.ok();
    assert_eq!(
        (&stats["orphanedFiles"], &stats["orphanedSize"]),
        (&json!(1), &json!(100))
    );
    let orphans = send(&admin, "GET", "orphans", json!({})).await.ok();
    assert_eq!(orphans["orphans"][0]["filename"], "stray.png");

    let tried = send(&admin, "POST", "cleanup", json!({ "dryRun": true })).await;
    assert_eq!(tried.ok()["deletedFiles"], 1);
    assert!(stray.exists());

    let done = send(&admin, "POST", "cleanup", json!({ "dryRun": false }))
        .await
        .ok();
    assert_eq!(
        (&done["dryRun"], &done["freedBytes"]),
        (&json!(false), &json!(100))
    );
    assert!(!stray.exists());
}

#[rstest]
#[case("cleanup-media", json!({ "maxAgeDays": 0 }), "cleanup_age_invalid")]
#[case("cleanup-media", json!({ "maxAgeDays": 0.5 }), "cleanup_age_invalid")]
#[case("cleanup-media", json!({}), "validation_failed")]
#[case("cleanup-tus", json!({ "maxAgeHours": -1 }), "cleanup_age_invalid")]
#[case("cleanup", json!({ "dryRun": "yes" }), "validation_failed")]
#[tokio::test]
async fn an_age_that_makes_no_sense_deletes_nothing(
    #[case] route: &str,
    #[case] body: Value,
    #[case] code: &str,
) {
    let (_server, admin) = started().await;

    let refused = send(&admin, "POST", route, body).await;

    assert_eq!(refused.refusal(), (400, code.to_owned()));
}

#[tokio::test]
async fn files_that_are_old_enough_can_be_deleted() {
    let (_server, admin) = started().await;

    let media = send(&admin, "POST", "cleanup-media", json!({ "maxAgeDays": 30 })).await;
    let uploads = send(&admin, "POST", "cleanup-tus", json!({})).await;

    for answer in [media, uploads] {
        let answer = answer.ok();
        assert_eq!(answer["deletedFiles"], 0);
        assert_eq!(answer["dryRun"], false);
    }
}

#[tokio::test]
async fn the_disk_is_swept_only_when_the_owner_wants_that() {
    let (_server, admin) = started().await;

    let refused = send(&admin, "POST", "disk/sweep", json!({})).await;
    assert_eq!(refused.refusal(), (409, "disk_cleanup_disabled".to_owned()));

    let on = json!({ "diskCleanupEnabled": true, "diskCleanupThresholdPercent": 99 });
    admin.patch("/api/settings/instance", &on).await.ok();
    let status = send(&admin, "GET", "disk", json!({})).await.ok();

    assert_eq!(status["enabled"], true);
    assert_eq!(status["thresholdPercent"], 99);
    assert_eq!(status["checkIntervalMinutes"], 15);
    assert_eq!(status["lastRun"], Value::Null);
}
