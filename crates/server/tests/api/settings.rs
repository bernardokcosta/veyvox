//! What admins decide for everybody, and what everybody may know of it.

use rstest::rstest;
use serde_json::{Value, json};

use crate::common::{Person, TestServer, request};

const INSTANCE: &str = "/api/settings/instance";
const STREAMING: &str = "/api/settings/streaming";

/// A server with an admin and somebody else.
async fn started() -> (TestServer, Person, Person) {
    let server = TestServer::start().await;
    let (admin, other) = (server.person("alice").await, server.person("bob").await);
    (server, admin, other)
}

#[tokio::test]
async fn anybody_learns_what_the_instance_is() {
    let server = TestServer::start_with(|config| {
        config.settings.release.version = "2.0.0".to_owned();
        config.settings.release.commit = Some("0123abc".to_owned());
        config.settings.release.source_url = "https://example.com/source".to_owned();
        config.settings.registration_open = false;
    })
    .await;

    let info = request(server.address, "GET", "/api/instance/info", None, None)
        .await
        .ok();

    assert_eq!(
        info,
        json!({
            "name": "Veyvox",
            "version": "2.0.0",
            "protocol": 1,
            "commit": "0123abc",
            "sourceCodeUrl": "https://example.com/source",
            "registrationOpen": false,
            "spaceCreationOpen": true,
            "maxStickerSizeMb": 5,
            "termsRevision": 0,
        })
    );
}

#[rstest]
#[case(INSTANCE)]
#[case(STREAMING)]
#[tokio::test]
async fn only_admins_change_settings(#[case] path: &str) {
    let (server, _, other) = started().await;

    let refused = other.patch(path, &json!({})).await;
    assert_eq!(refused.refusal(), (403, "forbidden".to_owned()));

    let stranger = request(server.address, "PATCH", path, None, Some(&json!({}))).await;
    assert_eq!(stranger.status, 401);
}

#[tokio::test]
async fn only_admins_see_the_settings_but_everybody_the_limits_of_pictures() {
    let (server, admin, other) = started().await;

    assert_eq!(other.get(INSTANCE).await.refusal().0, 403);
    assert_eq!(
        other.get(STREAMING).await.ok(),
        admin.get(STREAMING).await.ok()
    );

    let stranger = request(server.address, "GET", STREAMING, None, None).await;
    assert_eq!(stranger.status, 401);
}

#[tokio::test]
async fn changed_settings_are_kept_and_the_others_stay() {
    let (server, admin, _) = started().await;
    let before = admin.get(INSTANCE).await.ok();

    let change = json!({
        "instanceName": " Home ",
        "registrationOpen": false,
        "gifApiKey": "secret-key-1234",
        "maxUploadSizeMb": 250,
        "diskCleanupEnabled": true,
        "diskCleanupThresholdPercent": 80,
        "diskCleanupTargetPercent": 75,
        "diskCleanupMinAgeDays": 30,
        "somethingRetired": 1,
    });
    let after = admin.patch(INSTANCE, &change).await.ok();

    let mut expected = before;
    for (name, value) in [
        ("instanceName", json!("Home")),
        ("registrationOpen", json!(false)),
        ("gifApiKey", json!("****1234")),
        ("gifEnabled", json!(true)),
        ("maxUploadSizeMb", json!(250)),
        ("diskCleanupEnabled", json!(true)),
        ("diskCleanupThresholdPercent", json!(80)),
        ("diskCleanupTargetPercent", json!(75)),
        ("diskCleanupMinAgeDays", json!(30)),
    ] {
        expected[name] = value;
    }
    assert_eq!(after, expected);
    assert_eq!(admin.get(INSTANCE).await.ok(), expected);

    let info = request(server.address, "GET", "/api/instance/info", None, None).await;
    assert_eq!(info.ok()["registrationOpen"], false);
}

#[tokio::test]
async fn a_key_survives_being_sent_back_as_it_was_shown() {
    let (_server, admin, _) = started().await;
    let set = json!({ "gifApiKey": "secret-key-1234", "giphyApiKey": "another-5678" });
    admin.patch(INSTANCE, &set).await.ok();

    let shown = json!({ "gifApiKey": "****1234", "giphyApiKey": "" });
    let after = admin.patch(INSTANCE, &shown).await.ok();

    assert_eq!(after["gifApiKey"], "****1234");
    assert_eq!(after["giphyEnabled"], false);
    assert_eq!(after.get("giphyApiKey"), None);
}

#[rstest]
#[case::no_name(json!({ "instanceName": " " }), "instance_name_length")]
#[case::a_long_name(json!({ "instanceName": "n".repeat(33) }), "instance_name_length")]
#[case::nothing_to_upload(json!({ "maxUploadSizeMb": 0 }), "upload_limit_out_of_range")]
#[case::half_a_sticker(json!({ "maxStickerSizeMb": 0.5 }), "sticker_limit_out_of_range")]
#[case::early(json!({ "diskCleanupThresholdPercent": 49 }), "disk_cleanup_threshold_out_of_range")]
#[case::late(json!({ "diskCleanupThresholdPercent": 100 }), "disk_cleanup_threshold_out_of_range")]
#[case::no_gap(json!({ "diskCleanupThresholdPercent": 80, "diskCleanupTargetPercent": 76 }), "disk_cleanup_target_out_of_range")]
#[case::nothing_left(json!({ "diskCleanupTargetPercent": 9 }), "disk_cleanup_target_out_of_range")]
#[case::below_the_target(json!({ "diskCleanupThresholdPercent": 50 }), "disk_cleanup_target_out_of_range")]
#[case::fresh_files(json!({ "diskCleanupMinAgeDays": 0 }), "disk_cleanup_age_out_of_range")]
#[case::a_text(json!({ "registrationOpen": "yes" }), "validation_failed")]
#[tokio::test]
async fn a_setting_that_makes_no_sense_changes_nothing(#[case] change: Value, #[case] code: &str) {
    let (_server, admin, _) = started().await;
    let before = admin.get(INSTANCE).await.ok();

    let refused = admin.patch(INSTANCE, &change).await;

    assert_eq!(refused.refusal(), (400, code.to_owned()));
    assert_eq!(admin.get(INSTANCE).await.ok(), before);
}

#[tokio::test]
async fn everybody_learns_when_spaces_can_no_longer_be_created() {
    let (_server, admin, other) = started().await;
    let mut socket = other.connect().await;

    let same = json!({ "spaceCreationOpen": true, "instanceName": "Home" });
    admin.patch(INSTANCE, &same).await.ok();
    let closed = json!({ "spaceCreationOpen": false });
    admin.patch(INSTANCE, &closed).await.ok();

    // The first change said nothing, so the first event is the second one.
    let event = socket.wait_for("instance_settings_updated").await;
    assert_eq!(event["spaceCreationOpen"], false);
}

#[tokio::test]
async fn changed_limits_are_kept_and_the_others_stay() {
    let (_server, admin, other) = started().await;
    let before = admin.get(STREAMING).await.ok();

    let change = json!({
        "maxBitrateKbps": 40000,
        "allowedResolutions": ["native", 1080, 720, 1080],
        "allowedFramerates": [60, 30],
        "maxFramerate": 60,
        "bitrateMatrixOverrides": { "1080_60": 12000 },
        "camera": { "mode": "user-choice", "maxBitrateKbps": 6000 },
    });
    let after = admin.patch(STREAMING, &change).await.ok();

    let mut expected = before;
    expected["maxBitrateKbps"] = json!(40000);
    expected["allowedResolutions"] = json!([720, 1080, "native"]);
    expected["allowedFramerates"] = json!([30, 60]);
    expected["maxFramerate"] = json!(60);
    expected["bitrateMatrixOverrides"] = json!({ "1080_60": 12000 });
    expected["camera"]["mode"] = json!("user-choice");
    expected["camera"]["maxBitrateKbps"] = json!(6000);
    assert_eq!(after, expected);
    assert_eq!(other.get(STREAMING).await.ok(), expected);

    let cleared = json!({ "bitrateMatrixOverrides": {} });
    let after = admin.patch(STREAMING, &cleared).await.ok();
    assert_eq!(after["bitrateMatrixOverrides"], Value::Null);
}

#[rstest]
#[case::slow(json!({ "maxBitrateKbps": 499 }), "streaming_max_bitrate_out_of_range")]
#[case::fast(json!({ "maxBitrateKbps": 1_000_001 }), "streaming_max_bitrate_out_of_range")]
#[case::nothing(json!({ "minBitrateKbps": 99 }), "streaming_min_bitrate_out_of_range")]
#[case::crossed(json!({ "minBitrateKbps": 5000, "maxBitrateKbps": 5000 }), "streaming_min_bitrate_not_below_max")]
#[case::a_small_step(json!({ "bitrateStepKbps": 49 }), "streaming_bitrate_step_out_of_range")]
#[case::no_resolution(json!({ "allowedResolutions": [] }), "streaming_resolutions_required")]
#[case::odd_resolution(json!({ "allowedResolutions": [720, 999] }), "streaming_resolutions_invalid")]
#[case::no_framerate(json!({ "allowedFramerates": [] }), "streaming_framerates_required")]
#[case::odd_framerate(json!({ "allowedFramerates": [61] }), "streaming_framerates_invalid")]
#[case::odd_maximum(json!({ "maxResolution": 1000 }), "streaming_max_resolution_invalid")]
#[case::odd_speed(json!({ "maxFramerate": 61 }), "streaming_max_framerate_invalid")]
#[case::a_list(json!({ "bitrateMatrixOverrides": [] }), "streaming_bitrate_matrix_invalid")]
#[case::odd_cell(json!({ "bitrateMatrixOverrides": { "1080": 5000 } }), "streaming_bitrate_matrix_key_invalid")]
#[case::odd_value(json!({ "bitrateMatrixOverrides": { "1080_60": 0 } }), "streaming_bitrate_matrix_value_invalid")]
#[case::camera_mode(json!({ "camera": { "mode": "free" } }), "camera_mode_invalid")]
#[case::camera_sizes(json!({ "camera": { "allowedResolutions": [] } }), "camera_resolutions_invalid")]
#[case::camera_speeds(json!({ "camera": { "allowedFramerates": [31] } }), "camera_framerates_invalid")]
#[case::camera_bitrate(json!({ "camera": { "minBitrateKbps": 9000, "maxBitrateKbps": 9000 } }), "camera_bitrate_out_of_range")]
#[case::camera_default(json!({ "camera": { "defaultBitrateKbps": 1_000_000 } }), "camera_bitrate_out_of_range")]
#[case::camera_choice(json!({ "camera": { "defaultResolution": 999 } }), "camera_default_not_allowed")]
#[tokio::test]
async fn a_limit_that_makes_no_sense_changes_nothing(#[case] change: Value, #[case] code: &str) {
    let (_server, admin, _) = started().await;
    let before = admin.get(STREAMING).await.ok();

    let refused = admin.patch(STREAMING, &change).await;

    assert_eq!(refused.refusal(), (400, code.to_owned()));
    assert_eq!(admin.get(STREAMING).await.ok(), before);
}

#[tokio::test]
async fn a_refusal_says_what_would_be_right() {
    let (_server, admin, _) = started().await;

    let change = json!({ "allowedFramerates": [30, 61, "fast"] });
    let refused = admin.patch(STREAMING, &change).await.json();

    assert_eq!(
        refused["details"],
        json!({ "invalid": "61, fast", "allowed": "30, 45, 60, 75, 90, 120" })
    );
}
