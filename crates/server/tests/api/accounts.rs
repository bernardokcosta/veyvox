//! Signing up and in over HTTP.

use crate::common::{TestServer, request};
use rstest::rstest;
use serde_json::{Value, json};
use veyvox_store::StoreError;

#[tokio::test]
async fn the_first_account_manages_the_instance_and_the_second_does_not() {
    let server = TestServer::start().await;
    let register = |name: &str| json!({ "username": name, "password": "password123", "displayName": " Al ", "acceptedTerms": { "veyvox": 1 } });

    let first = server.post("/api/auth/register", &register("Alice")).await;
    let second = server
        .post("/api/auth/register", &register("bob"))
        .await
        .ok();

    assert_eq!(first.status, 201);
    let user = &first.json()["user"];
    assert_eq!(
        (&user["username"], &user["displayName"], &user["isAdmin"]),
        (&json!("alice"), &json!("Al"), &json!(true))
    );
    assert_eq!(user["showActivity"], true);
    assert_eq!(user["directConnections"], true);
    assert_eq!(user["errorReports"], true);
    assert!(user.get("passwordHash").is_none());
    assert_eq!(second["user"]["isAdmin"], false);
}

#[rstest]
#[case::no_name(json!({ "password": "password123" }), 400, "username_required")]
#[case::no_password(json!({ "username": "alice" }), 400, "password_required")]
#[case::short_name(json!({ "username": "al", "password": "password123" }), 400, "username_length_invalid")]
#[case::other_letters(json!({ "username": "al ice", "password": "password123" }), 400, "username_characters_invalid")]
#[case::short_password(json!({ "username": "alice", "password": "1234567" }), 400, "password_too_short")]
#[case::taken(json!({ "username": "ROOT", "password": "password123", "acceptedTerms": { "veyvox": 1 } }), 409, "username_taken")]
#[case::no_object(json!([1]), 400, "validation_failed")]
#[tokio::test]
async fn a_bad_registration_is_refused(
    #[case] body: Value,
    #[case] status: u16,
    #[case] code: &str,
) {
    let server = TestServer::start().await;
    server.person("root").await;

    assert_eq!(
        server.post("/api/auth/register", &body).await.refusal(),
        (status, code.to_owned())
    );
}

#[tokio::test]
async fn an_account_signs_in_with_its_name_in_any_case() {
    let server = TestServer::start().await;
    let alice = server.person("alice").await;

    let answer = server
        .post(
            "/api/auth/login",
            &json!({ "username": " ALICE ", "password": "password123" }),
        )
        .await
        .ok();

    assert_eq!(answer["user"]["id"], alice.id);
}

#[tokio::test]
async fn a_wrong_password_and_a_wrong_name_are_refused_alike() {
    let server = TestServer::start().await;
    server.person("alice").await;

    for (name, password) in [("alice", "password124"), ("nobody", "password123")] {
        let answer = server
            .post(
                "/api/auth/login",
                &json!({ "username": name, "password": password }),
            )
            .await;
        assert_eq!(answer.refusal(), (401, "invalid_credentials".to_owned()));
    }
}

#[tokio::test]
async fn guessing_a_password_is_slowed_down() {
    let server = TestServer::start().await;
    server.person("alice").await;
    let guess = json!({ "username": "alice", "password": "wrong password" });
    for _ in 0..10 {
        assert_eq!(server.post("/api/auth/login", &guess).await.status, 401);
    }

    let answer = server.post("/api/auth/login", &guess).await;

    assert_eq!(answer.refusal(), (429, "rate_limited".to_owned()));
    assert!(answer.headers.contains("retry-after: "));
}

#[tokio::test]
async fn while_registration_is_closed_an_invite_lets_exactly_as_many_in_as_it_says() {
    let server = TestServer::start_with(|config| config.settings.registration_open = false).await;
    let token = "AAAAAAAAAAAAAAAAAAAAAA";
    let write = server.app.store.write(move |write| {
        write.execute_batch(&format!(
            "INSERT INTO users (id, username, password_hash, created_at) VALUES (1, 'root', '', 0);
             INSERT INTO invite_links (id, token, name, created_by, max_uses, created_at)
             VALUES (2, '{token}', 'friends', 1, 1, 0);"
        ))?;
        Ok::<_, StoreError>(())
    });
    write.await.unwrap();
    let register = |name: &str, invite: Value| {
        json!({
            "username": name, "password": "password123", "inviteToken": invite,
            "acceptedTerms": { "veyvox": 1 },
        })
    };
    let try_with = async |name: &str, invite: Value| {
        server
            .post("/api/auth/register", &register(name, invite))
            .await
    };

    assert_eq!(
        server
            .get(&format!("/api/auth/check-invite?token={token}"))
            .await
            .ok(),
        json!({ "valid": true, "name": "friends" })
    );
    assert_eq!(
        try_with("alice", Value::Null).await.refusal(),
        (403, "invite_required".to_owned())
    );
    assert_eq!(
        try_with("alice", json!("B".repeat(22))).await.refusal(),
        (403, "invite_invalid".to_owned())
    );
    let (alice, bob) = tokio::join!(
        try_with("alice", json!(token)),
        try_with("bob", json!(token))
    );

    let mut statuses = [alice.status, bob.status];
    statuses.sort_unstable();
    assert_eq!(statuses, [201, 403]);
    assert_eq!(
        server
            .get(&format!("/api/auth/check-invite?token={token}"))
            .await
            .ok(),
        json!({ "valid": false, "reason": "exhausted" }),
    );
}

#[tokio::test]
async fn a_name_can_be_checked_before_signing_up() {
    let server = TestServer::start().await;
    server.person("alice").await;
    let check = async |name: &str| {
        server
            .get(&format!("/api/auth/check-username?username={name}"))
            .await
    };

    assert_eq!(check("bob").await.ok(), json!({ "available": true }));
    assert_eq!(check("ALICE").await.ok(), json!({ "available": false }));
    assert_eq!(check("a").await.ok()["code"], "username_length_invalid");
    assert_eq!(
        check("").await.refusal(),
        (400, "username_required".to_owned())
    );
}

#[tokio::test]
async fn an_answer_protects_who_opens_it() {
    let server = TestServer::start().await;

    let answer = server.get("/api/health").await;

    for header in [
        "content-security-policy: default-src 'self'; script-src 'self' 'wasm-unsafe-eval'",
        "x-content-type-options: nosniff",
        "x-frame-options: deny",
    ] {
        assert!(
            answer.headers.contains(header),
            "{header} is missing from {}",
            answer.headers
        );
    }
}

#[tokio::test]
async fn an_unknown_path_of_the_api_is_not_the_web_client() {
    let server = TestServer::start().await;

    assert_eq!(
        server.get("/api/nothing").await.refusal(),
        (404, "not_found".to_owned())
    );
    assert_eq!(
        request(server.address, "GET", "/api/nothing", Some("x"), None)
            .await
            .status,
        404
    );
}

#[tokio::test]
async fn every_other_path_is_the_page_of_the_web_client() {
    let server = TestServer::start().await;
    let web = server.directory.path().join("web");
    std::fs::create_dir_all(web.join("assets")).unwrap();
    std::fs::write(web.join("index.html"), "the page").unwrap();
    std::fs::write(web.join("assets/a-1.js"), "a script").unwrap();

    let page = server.get("/channels/1").await;
    let script = server.get("/assets/a-1.js").await;

    assert_eq!((page.status, page.text.as_str()), (200, "the page"));
    assert!(page.headers.contains("cache-control: private, no-cache"));
    assert_eq!(script.text, "a script");
    assert!(script.headers.contains("immutable"));
}
