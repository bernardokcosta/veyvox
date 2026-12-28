//! Messages in direct conversations, over HTTP and over the WebSocket.

use rstest::rstest;
use serde_json::{Value, json};

use crate::{
    common::{Person, TestServer},
    dms::{change, group, heard, open, three},
};

/// A conversation of two and the path of its messages.
async fn pair(server: &TestServer) -> (Person, Person, String) {
    let (alice, bob, _) = three(server).await;
    let id = open(&alice, &bob).await;
    (alice, bob, format!("/api/dm/{id}/messages"))
}

fn path_of(message: &Value) -> String {
    format!("/api/dm/messages/{}", message["id"].as_str().unwrap())
}

#[tokio::test]
async fn a_message_is_sent_changed_and_deleted_in_front_of_both() {
    let server = TestServer::start().await;
    let (alice, bob, path) = pair(&server).await;
    let (mut own, mut other) = (alice.connect().await, bob.connect().await);

    let answer = alice.post(&path, &json!({ "content": " hi \n" })).await;
    assert_eq!(answer.status, 201);
    let message = answer.json();
    assert_eq!(message["content"], "hi");
    assert_eq!(message["dmChannelId"], message["channelId"]);
    assert_eq!(own.wait_for("dm_message_created").await["message"], message);
    assert_eq!(
        other.wait_for("dm_message_created").await["message"],
        message
    );
    assert_eq!(bob.get(&path).await.ok()[0], message);

    let edited = alice
        .patch(&path_of(&message), &json!({ "content": "hello" }))
        .await
        .ok();
    assert_eq!(edited["content"], "hello");
    assert!(edited["editedAt"].is_i64());
    assert_eq!(
        other.wait_for("dm_message_updated").await["message"],
        edited
    );

    alice.delete(&path_of(&message)).await.ok();
    let deleted = other.wait_for("dm_message_deleted").await;
    assert_eq!(deleted["messageId"], message["id"]);
    assert_eq!(deleted["dmChannelId"], message["dmChannelId"]);
    assert_eq!(bob.get(&path).await.ok(), json!([]));
}

#[tokio::test]
async fn the_same_goes_over_the_websocket() {
    let server = TestServer::start().await;
    let (alice, bob, path) = pair(&server).await;
    let (mut own, mut other) = (alice.connect().await, bob.connect().await);
    let id = path.split('/').nth(3).unwrap();

    own.send(&json!({ "type": "dm_message_create", "dmChannelId": id, "content": "hi" }))
        .await;
    let message = other.wait_for("dm_message_created").await["message"].clone();
    own.send(&json!({ "type": "dm_message_edit", "messageId": message["id"], "content": "ho" }))
        .await;
    let edited = other.wait_for("dm_message_updated").await;
    assert_eq!(edited["message"]["content"], "ho");

    other
        .send(&json!({ "type": "dm_message_edit", "messageId": message["id"], "content": "no" }))
        .await;
    assert_eq!(other.wait_for("error").await["code"], "not_message_author");
    other
        .send(&json!({ "type": "dm_message_delete", "messageId": message["id"] }))
        .await;
    assert_eq!(other.wait_for("error").await["code"], "not_message_author");
    own.send(&json!({ "type": "dm_message_create", "dmChannelId": id, "content": " " }))
        .await;
    assert_eq!(own.wait_for("error").await["code"], "content_required");

    own.send(&json!({ "type": "dm_message_delete", "messageId": message["id"] }))
        .await;
    other.wait_for("dm_message_deleted").await;
}

#[rstest]
#[case::empty(json!({ "content": "  " }), "content_required")]
#[case::long(json!({ "content": "x".repeat(4001) }), "content_too_long")]
#[case::answers_nothing(json!({ "content": "x", "replyToId": "1" }), "reply_target_invalid")]
#[case::without_the_file(json!({ "attachments": ["1"] }), "attachment_invalid")]
#[case::with_a_bad_name(json!({ "content": "x", "clientId": "short" }), "validation_failed")]
#[case::no_text(json!({ "content": 1 }), "validation_failed")]
#[tokio::test]
async fn a_message_that_is_not_all_right_is_refused(#[case] body: Value, #[case] code: &str) {
    let server = TestServer::start().await;
    let (alice, _, path) = pair(&server).await;

    assert_eq!(
        alice.post(&path, &body).await.refusal(),
        (400, code.to_owned())
    );
}

#[tokio::test]
async fn a_file_is_sent_by_whoever_uploaded_it_and_once() {
    let server = TestServer::start().await;
    let (alice, bob, path) = pair(&server).await;
    change(
        &server,
        format!(
            "INSERT INTO attachments (id, uploader_id, filename, original_name, mimetype, size, created_at) \
             VALUES (7, {}, 'a.png', 'a.png', 'image/png', 9, 0)",
            alice.id
        ),
    )
    .await;
    let send = json!({ "attachments": ["7"] });

    assert_eq!(
        bob.post(&path, &send).await.refusal(),
        (400, "attachment_not_owned".to_owned())
    );
    let message = alice.post(&path, &send).await.ok();
    assert_eq!(message["attachments"][0]["filename"], "a.png");
    assert_eq!(
        alice.post(&path, &send).await.refusal(),
        (400, "attachment_invalid".to_owned())
    );
}

#[tokio::test]
async fn sending_again_with_the_same_name_does_not_send_twice() {
    let server = TestServer::start().await;
    let (alice, bob, path) = pair(&server).await;
    let mut socket = bob.connect().await;
    let body = json!({ "content": "once", "clientId": "a-name-of-it" });

    let (one, two) = tokio::join!(alice.post(&path, &body), alice.post(&path, &body));

    let mut statuses = [one.status, two.status];
    statuses.sort_unstable();
    assert_eq!(statuses, [200, 201]);
    assert_eq!(one.json(), two.json());
    assert_eq!(
        heard(&mut socket).await,
        ["dm_typing_stop", "dm_channel_created", "dm_message_created"]
    );
}

#[tokio::test]
async fn a_message_answers_one_of_the_same_conversation() {
    let server = TestServer::start().await;
    let (alice, bob, carol) = three(&server).await;
    let elsewhere = format!("/api/dm/{}/messages", open(&alice, &bob).await);
    let group = format!(
        "/api/dm/{}/messages",
        group(&server, &alice, &[&bob, &carol]).await
    );
    let other = alice
        .post(&elsewhere, &json!({ "content": "x" }))
        .await
        .ok();
    let added = bob.get(&group).await.ok()[0].clone();
    assert_eq!(added["type"], "system");

    let answer = |to: &Value| json!({ "content": "yes", "replyToId": to["id"] });
    assert_eq!(
        alice.post(&group, &answer(&other)).await.refusal(),
        (400, "reply_target_invalid".to_owned())
    );
    let answered = bob.post(&group, &answer(&added)).await.ok();
    assert_eq!(answered["replyTo"]["id"], added["id"]);
}

#[tokio::test]
async fn nobody_outside_reads_or_writes_and_a_channel_is_no_conversation() {
    let server = TestServer::start().await;
    let (alice, bob, path) = pair(&server).await;
    let dave = server.person("dave").await;
    let message = alice.post(&path, &json!({ "content": "x" })).await.ok();
    let edit = json!({ "content": "y" });

    let refused = [
        dave.get(&path).await,
        dave.post(&path, &edit).await,
        dave.patch(&path_of(&message), &edit).await,
        dave.delete(&path_of(&message)).await,
        alice.get("/api/dm/1/messages").await,
    ];
    for answer in refused {
        assert_eq!(answer.refusal(), (403, "not_dm_member".to_owned()));
    }
    let foreign = [
        bob.patch(&path_of(&message), &edit).await,
        bob.delete(&path_of(&message)).await,
    ];
    for answer in foreign {
        assert_eq!(answer.refusal(), (403, "not_message_author".to_owned()));
    }

    let space = alice
        .post("/api/spaces", &json!({ "name": "Home" }))
        .await
        .ok();
    let space = alice
        .get(&format!("/api/spaces/{}", space["id"].as_str().unwrap()))
        .await
        .ok();
    let channels = space["channels"].as_array().unwrap();
    let text = channels.iter().find(|one| one["type"] == "text").unwrap();
    let channel = format!("/api/channels/{}/messages", text["id"].as_str().unwrap());
    let in_channel = alice.post(&channel, &json!({ "content": "x" })).await.ok();
    let as_channel = |message: &Value| format!("/api/messages/{}", message["id"].as_str().unwrap());
    let elsewhere = [
        alice.patch(&path_of(&in_channel), &edit).await,
        alice.delete(&path_of(&in_channel)).await,
        alice.patch(&as_channel(&message), &edit).await,
        alice.delete(&as_channel(&message)).await,
    ];
    for answer in elsewhere {
        assert_eq!(answer.refusal(), (404, "message_not_found".to_owned()));
    }
}

#[tokio::test]
async fn what_the_server_wrote_cannot_be_edited() {
    let server = TestServer::start().await;
    let (alice, bob, carol) = three(&server).await;
    let id = group(&server, &alice, &[&bob, &carol]).await;
    let added = alice.get(&format!("/api/dm/{id}/messages")).await.ok()[0].clone();

    let answer = alice
        .patch(&path_of(&added), &json!({ "content": "x" }))
        .await;

    assert_eq!(
        answer.refusal(),
        (403, "system_message_immutable".to_owned())
    );
}

#[tokio::test]
async fn the_conversation_with_a_deleted_account_can_only_be_read() {
    let server = TestServer::start().await;
    let (alice, bob, path) = pair(&server).await;
    let message = alice.post(&path, &json!({ "content": "bye" })).await.ok();
    let end = json!({ "username": "bob", "password": "password123" });
    bob.delete_with("/api/users/@me", &end).await.ok();

    let refused = [
        alice.post(&path, &json!({ "content": "bob?" })).await,
        alice
            .patch(&path_of(&message), &json!({ "content": "x" }))
            .await,
        alice.delete(&path_of(&message)).await,
    ];
    for answer in refused {
        assert_eq!(answer.refusal(), (403, "recipient_deleted".to_owned()));
    }
    assert_eq!(alice.get(&path).await.ok()[0]["content"], "bye");
    let dm = alice.post("/api/dm", &json!({ "userId": bob.id })).await;
    assert_eq!(dm.status, 200);
}

#[tokio::test]
async fn a_page_goes_on_in_both_directions() {
    let server = TestServer::start().await;
    let (alice, _, path) = pair(&server).await;
    let mut ids = Vec::new();
    for text in ["one", "two", "three", "four"] {
        let sent = alice.post(&path, &json!({ "content": text })).await.ok();
        ids.push(sent["id"].as_str().unwrap().to_owned());
    }
    let texts = |page: &Value| -> Vec<Value> {
        let page = page.as_array().unwrap();
        page.iter().map(|one| one["content"].clone()).collect()
    };

    let newest = alice.get(&format!("{path}?limit=2")).await;
    let before = alice
        .get(&format!("{path}?limit=2&before={}", ids[2]))
        .await;
    let after = alice.get(&format!("{path}?limit=2&after={}", ids[1])).await;
    let both = alice.get(&format!("{path}?before=1&after=2")).await;

    assert_eq!(texts(&newest.json()), ["three", "four"]);
    assert_eq!(texts(&before.json()), ["one", "two"]);
    assert_eq!(texts(&after.json()), ["three", "four"]);
    assert_eq!(both.refusal().0, 400);
}
