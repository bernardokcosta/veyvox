//! Icons of the games people play.

use base64::{Engine as _, prelude::BASE64_STANDARD};
use image::ImageFormat;
use serde_json::{Value, json};

use crate::{
    common::TestServer,
    raw::{fetch, picture, size},
};

fn icon(width: u32, format: ImageFormat) -> Value {
    json!({ "image": BASE64_STANDARD.encode(picture(width, width, format)) })
}

#[tokio::test]
async fn an_icon_can_be_loaded_by_anybody_and_is_there_once() {
    let server = TestServer::start().await;
    let (alice, bob) = (server.person("alice").await, server.person("bob").await);

    let kept = alice
        .post("/api/game-icons", &icon(400, ImageFormat::Png))
        .await
        .ok();
    let same = bob
        .post("/api/game-icons", &icon(400, ImageFormat::Png))
        .await
        .ok();

    assert_eq!(kept, same);
    let url = kept["url"].as_str().unwrap();
    let path = &url[url.find("/api/").unwrap()..];
    let file = fetch(&server, path).await;
    assert_eq!((file.status, size(&file.body)), (200, (256, 256)));
    assert_eq!(file.header("content-type"), Some("image/webp"));
    assert_eq!(file.header("x-content-type-options"), Some("nosniff"));
    let files = std::fs::read_dir(server.directory.path().join("uploads/game-icons"));
    assert_eq!(files.unwrap().count(), 1);

    for name in [format!("{}.webp", "0".repeat(64)), "a.webp".to_owned()] {
        let answer = fetch(&server, &format!("/api/game-icons/assets/{name}")).await;
        assert_eq!(answer.refusal(), (404, "game_icon_not_found".to_owned()));
    }
}

#[tokio::test]
async fn what_cannot_be_an_icon_is_refused() {
    let server = TestServer::start().await;
    let alice = server.person("alice").await;
    let huge = json!({ "image": BASE64_STANDARD.encode(vec![0; 512 * 1024 + 1]) });

    for (body, code) in [
        (icon(20, ImageFormat::Gif), "game_icon_invalid_image"),
        (huge, "game_icon_invalid_image"),
        (json!({ "image": "a=b" }), "validation_failed"),
        (json!({}), "validation_failed"),
    ] {
        let answer = alice.post("/api/game-icons", &body).await;
        assert_eq!(answer.refusal(), (400, code.to_owned()));
    }
    let body = icon(20, ImageFormat::Png);
    assert_eq!(server.post("/api/game-icons", &body).await.status, 401);
    let endless = json!({ "image": "A".repeat(2 * 1024 * 1024) });
    assert_eq!(alice.post("/api/game-icons", &endless).await.status, 413);

    for _ in 0..7 {
        alice.post("/api/game-icons", &body).await.ok();
    }
    let answer = alice.post("/api/game-icons", &body).await;
    assert_eq!(answer.refusal(), (429, "rate_limited".to_owned()));
}
