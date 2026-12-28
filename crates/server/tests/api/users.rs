//! Somebody's own account: profile, password, sidebar and the end of it.

use crate::common::{Person, Socket, TestServer};
use rstest::rstest;
use serde_json::{Value, json};
use veyvox_store::StoreError;

/// Puts a file there that somebody uploaded and did not use yet.
pub async fn upload(server: &TestServer, person: &Person, name: &str) {
    let directory = server.app.files.directory().to_owned();
    std::fs::create_dir_all(&directory).unwrap();
    std::fs::write(directory.join(name), "a picture").unwrap();

    let sql = format!(
        "INSERT INTO attachments (id, uploader_id, filename, original_name, mimetype, size, created_at) \
         VALUES (abs(random()) >> 1, {}, '{name}', '{name}', 'image/png', 9, 0)",
        person.id
    );
    let write = server
        .app
        .store
        .write(move |write| write.execute_batch(&sql).map_err(StoreError::from));
    write.await.unwrap();
}

/// Waits until a file is gone: they are deleted after the answer.
pub async fn is_deleted(server: &TestServer, name: &str) -> bool {
    let path = server.app.files.directory().join(name);
    for _ in 0..100 {
        if !path.exists() {
            return true;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    false
}

#[tokio::test]
async fn a_changed_profile_is_shown_to_whoever_knows_them() {
    let server = TestServer::start().await;
    let (alice, bob, carol) = (
        server.person("alice").await,
        server.person("bob").await,
        server.person("carol").await,
    );
    let space = alice
        .post("/api/spaces", &json!({ "name": "Home" }))
        .await
        .ok();
    server.join(&bob, space["id"].as_str().unwrap()).await;
    let (mut own, mut friend, mut stranger) = (
        alice.connect().await,
        bob.connect().await,
        carol.connect().await,
    );

    let changed = alice
        .patch("/api/users/@me", &json!({ "displayName": " Al ", "bio": "", "accentColor": "#A0b1C2", "avatarColor": "mint" }))
        .await
        .ok();

    assert_eq!(
        (&changed["displayName"], &changed["bio"]),
        (&json!("Al"), &Value::Null)
    );
    assert_eq!(
        (&changed["accentColor"], &changed["avatarColor"]),
        (&json!("#A0b1C2"), &json!("mint"))
    );
    assert!(changed["profileUpdatedAt"].as_i64().unwrap() > 0);
    assert_eq!(
        own.wait_for("user_updated").await["user"]["developerMode"],
        false
    );
    let seen = friend.wait_for("user_updated").await;
    assert_eq!(seen["user"]["displayName"], "Al");
    assert!(seen["user"].get("developerMode").is_none());
    assert!(
        stranger
            .drain()
            .await
            .iter()
            .all(|event| event["type"] != "user_updated")
    );
    assert_eq!(alice.get("/api/users/@me").await.ok()["displayName"], "Al");
}

#[rstest]
#[case::nothing(json!({}), "no_fields_to_update")]
#[case::a_long_name(json!({ "displayName": "x".repeat(33) }), "display_name_too_long")]
#[case::a_long_bio(json!({ "bio": "x".repeat(191) }), "bio_too_long")]
#[case::a_long_status(json!({ "customStatus": "x".repeat(129) }), "custom_status_too_long")]
#[case::no_color(json!({ "accentColor": "red" }), "accent_color_invalid")]
#[case::another_color(json!({ "avatarColor": "red" }), "avatar_color_invalid")]
#[case::offline(json!({ "status": "offline" }), "status_invalid")]
#[case::no_boolean(json!({ "discoverable": 1 }), "validation_failed")]
#[case::a_file_that_is_not_there(json!({ "avatar": "a.png" }), "avatar_url_invalid")]
#[case::a_path(json!({ "banner": "../a.png" }), "banner_url_invalid")]
#[case::a_password_in_the_address(json!({ "avatar": "https://a:b@example.com/a.png" }), "avatar_url_invalid")]
#[tokio::test]
async fn a_change_that_is_not_all_right_is_refused(#[case] change: Value, #[case] code: &str) {
    let server = TestServer::start().await;
    let alice = server.person("alice").await;

    assert_eq!(
        alice.patch("/api/users/@me", &change).await.refusal(),
        (400, code.to_owned())
    );
}

#[tokio::test]
async fn a_picture_is_an_own_upload_and_the_old_one_goes() {
    let server = TestServer::start().await;
    let (alice, bob) = (server.person("alice").await, server.person("bob").await);
    upload(&server, &alice, "one.png").await;
    upload(&server, &alice, "two.png").await;
    let choose = |name: &str| json!({ "avatar": format!("/api/uploads/{name}") });

    assert_eq!(
        bob.patch("/api/users/@me", &choose("one.png"))
            .await
            .refusal()
            .1,
        "avatar_url_invalid"
    );
    assert_eq!(
        alice.patch("/api/users/@me", &choose("one.png")).await.ok()["avatar"],
        "one.png"
    );
    assert_eq!(
        alice.patch("/api/users/@me", &choose("two.png")).await.ok()["avatar"],
        "two.png"
    );

    assert!(is_deleted(&server, "one.png").await);
    assert!(server.app.files.directory().join("two.png").exists());
}

#[tokio::test]
async fn a_new_password_ends_every_session_but_the_one_it_answers_with() {
    let server = TestServer::start().await;
    let mut alice = server.person("alice").await;
    let mut socket = alice.connect().await;
    let change =
        |current: &str, new: &str| json!({ "currentPassword": current, "newPassword": new });
    let path = "/api/users/@me/change-password";

    assert_eq!(
        alice
            .post(path, &change("password123", "short"))
            .await
            .refusal()
            .1,
        "password_too_short"
    );
    assert_eq!(
        alice
            .post(path, &change("password124", "another password"))
            .await
            .refusal(),
        (403, "current_password_incorrect".to_owned())
    );
    let token = alice
        .post(path, &change("password123", "another password"))
        .await
        .ok()["token"]
        .clone();

    while socket.next().await.is_some() {}
    assert_eq!(
        alice.get("/api/users/@me").await.refusal(),
        (401, "unauthorized".to_owned())
    );
    let mut old = Socket::open(server.address).await;
    old.send(&json!({ "type": "resume", "token": alice.token, "session": socket.ready["session"], "seen": 0 })).await;
    assert_eq!(old.next().await.unwrap()["code"], "unauthorized");
    token.as_str().unwrap().clone_into(&mut alice.token);
    alice.get("/api/users/@me").await.ok();
    let sign_in = json!({ "username": "alice", "password": "another password" });
    server.post("/api/auth/login", &sign_in).await.ok();
}

#[tokio::test]
async fn a_password_can_be_checked_a_few_times() {
    let server = TestServer::start().await;
    let alice = server.person("alice").await;
    let check = async |password: &str| {
        alice
            .post(
                "/api/users/@me/verify-password",
                &json!({ "password": password }),
            )
            .await
    };

    assert_eq!(check("password123").await.ok(), json!({ "valid": true }));
    for _ in 0..9 {
        assert_eq!(check("wrong").await.ok(), json!({ "valid": false }));
    }
    assert_eq!(
        check("password123").await.refusal(),
        (429, "rate_limited".to_owned())
    );
}

#[tokio::test]
async fn an_account_ends_with_what_it_said_and_everybody_hears_of_it() {
    let server = TestServer::start().await;
    let (alice, bob) = (server.person("alice").await, server.person("bob").await);
    let space = alice
        .post("/api/spaces", &json!({ "name": "Home" }))
        .await
        .ok();
    let space_path = format!("/api/spaces/{}", space["id"].as_str().unwrap());
    server.join(&bob, space["id"].as_str().unwrap()).await;
    let channels = alice.get(&space_path).await.ok()["channels"].clone();
    let channel = channels
        .as_array()
        .unwrap()
        .iter()
        .find(|channel| channel["type"] == "text")
        .unwrap()["id"]
        .clone();
    let messages = format!("/api/channels/{}/messages", channel.as_str().unwrap());
    bob.post(&messages, &json!({ "content": "I was here" }))
        .await
        .ok();
    upload(&server, &bob, "bob.png").await;
    bob.patch("/api/users/@me", &json!({ "avatar": "bob.png" }))
        .await
        .ok();
    let mut socket = alice.connect().await;

    let end = |name: &str, password: &str| json!({ "username": name, "password": password });
    let path = "/api/users/@me";
    assert_eq!(
        bob.delete_with(path, &end("", "")).await.refusal().1,
        "username_confirmation_required"
    );
    assert_eq!(
        bob.delete_with(path, &end("alice", "password123"))
            .await
            .refusal()
            .1,
        "username_confirmation_mismatch"
    );
    assert_eq!(
        bob.delete_with(path, &end("bob", "wrong"))
            .await
            .refusal()
            .1,
        "account_deletion_password_incorrect"
    );
    let owner = alice.delete_with(path, &end("alice", "password123")).await;
    assert_eq!(
        owner.refusal(),
        (400, "account_deletion_blocked_owned_spaces".to_owned())
    );
    assert_eq!(owner.json()["details"]["ownedSpaces"][0]["name"], "Home");
    bob.delete_with(path, &end("bob", "password123")).await.ok();

    assert_eq!(
        socket.wait_for("member_left").await["userId"],
        json!(bob.id)
    );
    let left = socket.wait_for("user_updated").await["user"].clone();
    assert_eq!(
        (&left["isDeleted"], &left["username"], &left["avatar"]),
        (&json!(true), &json!("Deleted User"), &Value::Null)
    );
    assert_eq!(
        bob.get(path).await.refusal(),
        (401, "account_deleted".to_owned())
    );
    assert_eq!(alice.get(&messages).await.ok(), json!([]));
    assert_eq!(
        alice.get(&space_path).await.ok()["members"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert!(is_deleted(&server, "bob.png").await);
    server.person("bob").await;
}

#[tokio::test]
async fn spaces_are_arranged_in_folders_and_an_older_arrangement_loses() {
    let server = TestServer::start().await;
    let alice = server.person("alice").await;
    let mut ids = Vec::new();
    for name in ["one", "two"] {
        ids.push(
            alice
                .post("/api/spaces", &json!({ "name": name }))
                .await
                .ok()["id"]
                .clone(),
        );
    }
    let path = "/api/users/@me/space-layout";
    let mut socket = alice.connect().await;

    let folder = json!({ "name": "both", "color": null, "spaceIds": ids });
    let arranged = alice
        .put(path, &json!({ "items": [{ "t": "f", "id": "new:1" }], "folders": { "new:1": folder }, "updatedAt": 10 }))
        .await
        .ok();
    let older = alice
        .put(path, &json!({ "items": [], "folders": {}, "updatedAt": 9 }))
        .await
        .ok();

    let folder_id = &arranged["folders"][0]["id"];
    assert_eq!(arranged["items"], json!([{ "t": "f", "id": folder_id }]));
    assert_eq!(arranged["folders"][0]["spaceIds"], json!(ids));
    assert_eq!(older, arranged);
    assert_eq!(
        socket.wait_for("space_layout_updated").await["layout"],
        arranged["items"]
    );
    assert_eq!(
        alice.connect().await.ready["spaceLayout"],
        arranged["items"]
    );

    let without = alice
        .put(path, &json!({ "items": [{ "t": "s", "id": ids[1] }, { "t": "s", "id": ids[0] }], "folders": {} }))
        .await
        .ok();
    assert_eq!(without["folders"], json!([]));
}

#[rstest]
#[case::a_space_of_others(json!({ "items": [{ "t": "s", "id": "1" }], "folders": {} }))]
#[case::a_folder_that_is_not_there(json!({ "items": [{ "t": "f", "id": "new:1" }], "folders": {} }))]
#[case::a_folder_of_others(json!({ "items": [], "folders": { "1": { "name": null, "color": null, "spaceIds": [] } } }))]
#[case::a_long_name(json!({ "items": [], "folders": { "new:1": { "name": "x".repeat(101), "color": null, "spaceIds": [] } } }))]
#[case::a_long_color(json!({ "items": [], "folders": { "new:1": { "name": null, "color": "x".repeat(33), "spaceIds": [] } } }))]
#[case::another_kind(json!({ "items": [{ "t": "x", "id": "1" }], "folders": {} }))]
#[case::no_folders(json!({ "items": [] }))]
#[tokio::test]
async fn an_arrangement_of_something_else_is_refused(#[case] layout: Value) {
    let server = TestServer::start().await;
    let alice = server.person("alice").await;

    let answer = alice.put("/api/users/@me/space-layout", &layout).await;

    assert_eq!(answer.refusal(), (400, "validation_failed".to_owned()));
}

#[tokio::test]
async fn two_people_see_what_they_share() {
    let server = TestServer::start().await;
    let (alice, bob) = (server.person("alice").await, server.person("bob").await);
    let space = alice
        .post("/api/spaces", &json!({ "name": "Home" }))
        .await
        .ok();
    alice
        .post("/api/spaces", &json!({ "name": "Alone" }))
        .await
        .ok();
    server.join(&bob, space["id"].as_str().unwrap()).await;

    let mutuals = bob
        .get(&format!("/api/users/{}/mutuals", alice.id))
        .await
        .ok();

    assert_eq!(mutuals["mutualFriends"], json!([]));
    assert_eq!(mutuals["mutualSpaces"].as_array().unwrap().len(), 1);
    assert_eq!(mutuals["mutualSpaces"][0]["name"], "Home");
    assert_eq!(
        bob.get("/api/users/1").await.refusal(),
        (404, "user_not_found".to_owned())
    );
}
