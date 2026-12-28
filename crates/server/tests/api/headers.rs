//! What browsers are told with every answer.

use crate::{common::TestServer, raw::send};

#[tokio::test]
async fn pages_of_other_origins_may_ask_but_not_with_a_sign_in_of_the_browser() {
    let server = TestServer::start().await;
    let origin = ("Origin", "https://client.example.com");

    let asked = send(
        server.address,
        "OPTIONS",
        "/api/users/@me",
        &[
            origin,
            ("Access-Control-Request-Method", "PATCH"),
            ("Access-Control-Request-Headers", "authorization"),
        ],
        &[],
    )
    .await;
    let answer = send(server.address, "GET", "/api/health", &[origin], &[]).await;

    assert_eq!(asked.header("access-control-allow-origin"), Some("*"));
    assert_eq!(
        asked.header("access-control-allow-headers"),
        Some("authorization")
    );
    for answer in [&asked, &answer] {
        assert_eq!(answer.header("access-control-allow-credentials"), None);
        assert_eq!(answer.header("set-cookie"), None);
    }
    let exposed = answer.header("access-control-expose-headers").unwrap();
    assert!(exposed.contains("upload-offset") && exposed.contains("retry-after"));
}
