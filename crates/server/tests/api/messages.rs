//! Messages in channels, over HTTP and over the WebSocket.

use rstest::rstest;
use serde_json::{Value, json};
use veyvox_domain::permissions::Permissions;
use veyvox_store::StoreError;

use crate::{
    common::{Person, TestServer},
    place::Place,
};

/// A space of Alice with Bob in it, and its text channel.
async fn space_with_bob(server: &TestServer) -> (Person, Person, String) {
    let alice = server.person("alice").await;
    let bob = server.person("bob").await;
    let space = alice
        .post("/api/spaces", &json!({ "name": "Home" }))
        .await
        .ok();
    let id = space["id"].as_str().unwrap().to_owned();
    server.join(&bob, &id).await;

    let channels = alice.get(&format!("/api/spaces/{id}")).await.ok()["channels"].clone();
    let text = channels
        .as_array()
        .unwrap()
        .iter()
        .find(|channel| channel["type"] == "text")
        .unwrap();
    (alice, bob, text["id"].as_str().unwrap().to_owned())
}

#[tokio::test]
async fn a_message_is_answered_shown_to_everybody_and_kept() {
    let server = TestServer::start().await;
    let (alice, bob, channel) = space_with_bob(&server).await;
    let mut socket = bob.connect().await;
    let path = format!("/api/channels/{channel}/messages");

    let answer = alice
        .post(&path, &json!({ "content": "  hello <@&1> \n" }))
        .await;
    let shown = socket.wait_for("message_created").await;
    let history = bob.get(&path).await.ok();

    assert_eq!(answer.status, 201);
    let message = answer.json();
    assert_eq!(
        (&message["content"], &message["userId"]),
        (&json!("hello <@&1>"), &json!(alice.id))
    );
    assert_eq!(
        (&message["mentionEveryone"], &message["replyTo"]),
        (&json!(false), &Value::Null)
    );
    assert_eq!(shown["message"]["id"], message["id"]);
    assert_eq!(history[0]["id"], message["id"]);
    assert_eq!(history[0]["user"]["status"], "offline");
}

#[rstest]
#[case::empty(json!({ "content": "  " }), 400, "message_empty")]
#[case::long(json!({ "content": "x".repeat(4001) }), 400, "content_too_long")]
#[case::everyone(json!({ "content": "@everyone" }), 403, "missing_permission")]
#[case::answers_nothing(json!({ "content": "x", "replyToId": "1" }), 400, "reply_target_invalid")]
#[case::without_the_file(json!({ "attachments": ["1"] }), 400, "attachment_invalid")]
#[case::with_a_bad_name(json!({ "content": "x", "clientId": "short" }), 400, "validation_failed")]
#[tokio::test]
async fn a_message_that_is_not_all_right_is_refused(
    #[case] body: Value,
    #[case] status: u16,
    #[case] code: &str,
) {
    let server = TestServer::start().await;
    let (_, bob, channel) = space_with_bob(&server).await;

    let answer = bob
        .post(&format!("/api/channels/{channel}/messages"), &body)
        .await;

    assert_eq!(answer.refusal(), (status, code.to_owned()));
}

#[tokio::test]
async fn sending_the_same_request_twice_sends_one_message() {
    let server = TestServer::start().await;
    let (alice, _, channel) = space_with_bob(&server).await;
    let path = format!("/api/channels/{channel}/messages");
    let body = json!({ "content": "once", "clientId": "a-name-of-it" });

    let (one, other) = tokio::join!(alice.post(&path, &body), alice.post(&path, &body));

    let mut statuses = [one.status, other.status];
    statuses.sort_unstable();
    assert_eq!(statuses, [200, 201]);
    assert_eq!(one.json()["id"], other.json()["id"]);
    assert_eq!(alice.get(&path).await.ok().as_array().unwrap().len(), 1);
}

#[tokio::test]
async fn somebody_outside_neither_reads_nor_writes() {
    let server = TestServer::start().await;
    let (_, _, channel) = space_with_bob(&server).await;
    let carol = server.person("carol").await;
    let path = format!("/api/channels/{channel}/messages");

    assert_eq!(
        carol.get(&path).await.refusal(),
        (403, "missing_permission".to_owned())
    );
    assert_eq!(
        carol
            .post(&path, &json!({ "content": "x" }))
            .await
            .refusal(),
        (403, "missing_permission".to_owned())
    );
    assert_eq!(
        server.get(&path).await.refusal(),
        (401, "unauthorized".to_owned())
    );
    assert_eq!(
        carol.get("/api/channels/x/messages").await.refusal(),
        (404, "channel_not_found".to_owned())
    );
}

#[tokio::test]
async fn whoever_does_not_see_a_channel_any_more_changes_nothing_in_it() {
    let place = Place::new(Permissions::empty()).await;
    let message = place.write(&place.bob, &place.text, "mine").await;
    let own = format!("/api/messages/{message}");
    let hide = json!({
        "targetType": "role", "targetId": place.id, "allow": "0",
        "deny": Permissions::VIEW_CHANNEL.to_string(),
    });
    let overrides = format!("/api/channels/{}/overrides", place.text);
    place.owner.put(&overrides, &hide).await.ok();

    let messages = format!("/api/channels/{}/messages", place.text);
    let sent = place.bob.post(&messages, &json!({ "content": "x" })).await;
    let edited = place.bob.patch(&own, &json!({ "content": "x" })).await;
    let deleted = place.bob.delete(&own).await;

    assert_eq!(sent.refusal(), (403, "missing_permission".to_owned()));
    for answer in [edited, deleted] {
        assert_eq!(answer.refusal(), (404, "message_not_found".to_owned()));
    }
}

#[tokio::test]
async fn only_its_author_edits_a_message_and_a_moderator_can_delete_it() {
    let server = TestServer::start().await;
    let (alice, bob, channel) = space_with_bob(&server).await;
    let sent = bob
        .post(
            &format!("/api/channels/{channel}/messages"),
            &json!({ "content": "teh" }),
        )
        .await
        .ok();
    let path = format!("/api/messages/{}", sent["id"].as_str().unwrap());
    let mut socket = alice.connect().await;

    let refused = alice.patch(&path, &json!({ "content": "the" })).await;
    let edited = bob.patch(&path, &json!({ "content": "the" })).await.ok();
    let deleted = alice.delete(&path).await.ok();

    assert_eq!(
        refused.refusal(),
        (403, "message_edit_not_author".to_owned())
    );
    assert_eq!(edited["content"], "the");
    assert!(edited["editedAt"].is_i64());
    assert_eq!(deleted, json!({ "success": true }));
    assert_eq!(
        socket.wait_for("message_updated").await["message"]["content"],
        "the"
    );
    assert_eq!(
        socket.wait_for("message_deleted").await["messageId"],
        sent["id"]
    );
    assert_eq!(
        bob.delete(&path).await.refusal(),
        (404, "message_not_found".to_owned())
    );
}

#[tokio::test]
async fn a_channel_is_read_in_pages() {
    let server = TestServer::start().await;
    let (alice, _, channel) = space_with_bob(&server).await;
    let path = format!("/api/channels/{channel}/messages");
    let mut ids = Vec::new();
    for number in 0..5 {
        let sent = alice
            .post(&path, &json!({ "content": number.to_string() }))
            .await
            .ok();
        ids.push(sent["id"].as_str().unwrap().to_owned());
    }
    let page = async |query: String| {
        let page = alice.get(&format!("{path}?{query}")).await.ok();
        page.as_array()
            .unwrap()
            .iter()
            .map(|message| message["id"].as_str().unwrap().to_owned())
            .collect::<Vec<_>>()
    };

    assert_eq!(page("limit=2".to_owned()).await, ids[3..]);
    assert_eq!(page(format!("limit=2&before={}", ids[3])).await, ids[1..3]);
    assert_eq!(page(format!("limit=2&after={}", ids[0])).await, ids[1..3]);
}

#[tokio::test]
async fn an_answer_carries_what_it_answers() {
    let server = TestServer::start().await;
    let (alice, bob, channel) = space_with_bob(&server).await;
    let path = format!("/api/channels/{channel}/messages");
    let question = alice.post(&path, &json!({ "content": "who?" })).await.ok();

    let answer = bob
        .post(
            &path,
            &json!({ "content": "me", "replyToId": question["id"] }),
        )
        .await
        .ok();

    assert_eq!(
        (&answer["replyTo"]["content"], &answer["replyTo"]["replyTo"]),
        (&json!("who?"), &Value::Null)
    );
}

#[tokio::test]
async fn the_socket_sends_like_http_and_says_what_was_refused() {
    let server = TestServer::start().await;
    let (_, bob, channel) = space_with_bob(&server).await;
    let mut socket = bob.connect().await;

    socket
        .send(&json!({ "type": "message_create", "channelId": channel, "content": "hi" }))
        .await;
    let created = socket.wait_for("message_created").await;
    socket
        .send(&json!({ "type": "message_create", "channelId": channel, "content": "@here" }))
        .await;
    let refused = socket.wait_for("error").await;

    assert_eq!(created["message"]["content"], "hi");
    assert_eq!(
        (&refused["code"], &refused["details"]["permission"]),
        (&json!("missing_permission"), &json!("MENTION_EVERYONE"))
    );
}

#[tokio::test]
async fn writing_too_fast_is_slowed_down() {
    let server = TestServer::start().await;
    let (alice, _, channel) = space_with_bob(&server).await;
    let path = format!("/api/channels/{channel}/messages");
    let mut refused = None;
    for _ in 0..20 {
        let answer = alice.post(&path, &json!({ "content": "x" })).await;
        if answer.status != 201 {
            refused = Some(answer);
            break;
        }
    }

    let refused = refused.expect("a limit");
    assert_eq!(refused.refusal(), (429, "rate_limited".to_owned()));
    assert_eq!(refused.json()["rateLimitScope"], "action");
}

#[tokio::test]
async fn a_new_session_knows_what_is_unread_and_what_mentions_it() {
    let server = TestServer::start().await;
    let (alice, bob, channel) = space_with_bob(&server).await;
    let path = format!("/api/channels/{channel}/messages");
    for content in [
        "one".to_owned(),
        format!("<@{}>", bob.id),
        "@everyone".to_owned(),
        "`@everyone`".to_owned(),
    ] {
        alice.post(&path, &json!({ "content": content })).await.ok();
    }

    let ready = bob.connect().await.ready;

    assert_eq!(
        (
            &ready["unreadCounts"][&channel],
            &ready["unreadMentionCounts"][&channel]
        ),
        (&json!(4), &json!(2))
    );
    let own = alice.connect().await.ready;
    assert_eq!(own["unreadCounts"][&channel], 0);
}

#[tokio::test]
async fn a_space_shows_its_members_only_what_they_may_see() {
    let server = TestServer::start().await;
    let (alice, bob, channel) = space_with_bob(&server).await;
    let id = alice.get("/api/spaces").await.ok()[0]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let hide = format!(
        "INSERT INTO channel_overrides (channel_id, target_type, target_id, deny) VALUES ({channel}, 'role', {id}, 2)"
    );
    let app = server.app.clone();
    let space_id = id.parse().unwrap();
    let write = server.app.store.write(move |write| {
        write.execute_batch(&hide).map_err(StoreError::from)?;
        app.facts.refresh_space(write, space_id)
    });
    write.await.unwrap();

    let seen = |space: Value| space["channels"].as_array().unwrap().len();

    let path = format!("/api/spaces/{id}");
    assert_eq!(seen(alice.get(&path).await.ok()), 2);
    let of_bob = bob.get(&path).await.ok();
    assert!(of_bob["roles"][0].get("permissions").is_none());
    assert_eq!(seen(of_bob), 1);
}
