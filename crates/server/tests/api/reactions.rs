//! Reactions, over HTTP and the WebSocket.

use serde_json::{Value, json};
use veyvox_domain::permissions::Permissions;

use crate::place::{Place, heard, types};

const NONE: Permissions = Permissions::empty();
/// A heart, as it is in a path.
const HEART: &str = "%E2%9D%A4%EF%B8%8F";

fn path(message: &str, emoji: &str) -> String {
    format!("/api/messages/{message}/reactions/{emoji}")
}

fn answer(changed: bool) -> Value {
    json!({ "success": true, "changed": changed })
}

#[tokio::test]
async fn a_reaction_is_shown_to_everybody_once() {
    let place = Place::new(NONE).await;
    let message = place.write(&place.owner, &place.text, "x").await;
    let mut owner = place.owner.connect().await;
    let path = path(&message, HEART);

    assert_eq!(place.bob.put(&path, &json!({})).await.ok(), answer(true));
    assert_eq!(place.bob.put(&path, &json!({})).await.ok(), answer(false));
    let history = place
        .owner
        .get(&format!("/api/channels/{}/messages", place.text))
        .await
        .ok();
    assert_eq!(place.bob.delete(&path).await.ok(), answer(true));
    assert_eq!(place.bob.delete(&path).await.ok(), answer(false));

    let events = heard(&mut owner).await;
    assert_eq!(types(&events), ["reaction_added", "reaction_removed"]);
    let added = &events[0]["reaction"];
    assert_eq!(
        (
            &added["emoji"],
            &added["userId"],
            &added["user"]["username"]
        ),
        (
            &json!("\u{2764}\u{fe0f}"),
            &json!(place.bob.id),
            &json!("bob")
        )
    );
    assert_eq!(history[0]["reactions"][0]["id"], added["id"]);
    assert_eq!(
        events[1],
        json!({
            "type": "reaction_removed", "messageId": message, "userId": place.bob.id,
            "emoji": "\u{2764}\u{fe0f}",
        })
    );
}

#[tokio::test]
async fn the_socket_reacts_like_http() {
    let place = Place::new(NONE).await;
    let message = place.write(&place.owner, &place.text, "x").await;
    let mut bob = place.bob.connect().await;
    let event = |kind: &str| json!({ "type": kind, "messageId": message, "emoji": "wave" });

    bob.send(&event("reaction_add")).await;
    bob.wait_for("reaction_added").await;
    bob.send(&event("reaction_remove")).await;
    bob.wait_for("reaction_removed").await;
    bob.send(&json!({ "type": "reaction_add", "messageId": "1", "emoji": "wave" }))
        .await;

    assert_eq!(bob.wait_for("error").await["code"], "message_not_found");
}

#[tokio::test]
async fn reacting_needs_the_permission_and_taking_it_back_does_not() {
    let place = Place::new(NONE).await;
    let message = place.write(&place.owner, &place.text, "x").await;
    place.bob.put(&path(&message, "a"), &json!({})).await.ok();
    place
        .set(
            &place.owner,
            &place.text,
            "role",
            &place.id,
            NONE,
            Permissions::ADD_REACTIONS,
        )
        .await
        .ok();

    let refused = place.bob.put(&path(&message, "b"), &json!({})).await;
    let back = place.bob.delete(&path(&message, "a")).await;

    assert_eq!(refused.refusal(), (403, "missing_permission".to_owned()));
    assert_eq!(refused.json()["details"]["permission"], "ADD_REACTIONS");
    assert_eq!(back.ok(), answer(true));
}

#[tokio::test]
async fn a_message_somebody_cannot_see_does_not_exist_for_them() {
    let place = Place::new(NONE).await;
    let message = place.write(&place.owner, &place.text, "x").await;
    let dm = place.dm(&[&place.owner, &place.bob]).await;
    let private = place.write_dm(&place.owner, &dm, "x").await;
    place.hide(&place.text).await;

    for (person, message) in [
        (&place.bob, message.as_str()),
        (&place.admin, message.as_str()),
        (&place.moderator, private.as_str()),
        (&place.bob, "1"),
        (&place.bob, "x"),
    ] {
        for answer in [
            person.put(&path(message, "a"), &json!({})).await,
            person.delete(&path(message, "a")).await,
        ] {
            assert_eq!(answer.refusal(), (404, "message_not_found".to_owned()));
        }
    }
}

#[tokio::test]
async fn an_emoji_has_a_length() {
    let place = Place::new(NONE).await;
    let message = place.write(&place.owner, &place.text, "x").await;

    let longest = place
        .owner
        .put(&path(&message, &"x".repeat(200)), &json!({}))
        .await;
    let longer = place
        .owner
        .put(&path(&message, &"x".repeat(201)), &json!({}))
        .await;

    longest.ok();
    assert_eq!(longer.refusal(), (400, "validation_failed".to_owned()));
    assert_eq!(longer.json()["details"]["field"], "emoji");
}

#[tokio::test]
async fn people_react_in_direct_conversations_until_one_is_gone() {
    let place = Place::new(NONE).await;
    let dm = place.dm(&[&place.owner, &place.bob]).await;
    let message = place.write_dm(&place.owner, &dm, "x").await;
    let mut owner = place.owner.connect().await;

    place.bob.put(&path(&message, "a"), &json!({})).await.ok();
    owner.wait_for("reaction_added").await;
    place.delete_account(&place.bob).await;
    let refused = place.owner.put(&path(&message, "a"), &json!({})).await;

    assert_eq!(refused.refusal(), (403, "not_dm_member".to_owned()));
}

#[tokio::test]
async fn reacting_too_fast_is_slowed_down_but_repeating_is_not() {
    let place = Place::new(NONE).await;
    let message = place.write(&place.owner, &place.text, "x").await;
    for _ in 0..30 {
        place
            .bob
            .put(&path(&message, "same"), &json!({}))
            .await
            .ok();
    }

    let mut refusal = None;
    for number in 0..60 {
        let answer = place
            .bob
            .put(&path(&message, &number.to_string()), &json!({}))
            .await;
        if answer.status != 200 {
            refusal = Some(answer.refusal());
            break;
        }
    }

    assert_eq!(refusal, Some((429, "rate_limited".to_owned())));
}
