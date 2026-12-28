//! Pinned messages.

use serde_json::{Value, json};
use veyvox_domain::permissions::Permissions;

use crate::{
    common::Answer,
    place::{Place, heard, types},
};

const NONE: Permissions = Permissions::empty();

fn refused(status: u16, code: &str) -> (u16, String) {
    (status, code.to_owned())
}

fn messages(pins: &Answer) -> Vec<String> {
    pins.ok()["pins"]
        .as_array()
        .unwrap()
        .iter()
        .map(|pin| pin["message"]["content"].as_str().unwrap().to_owned())
        .collect()
}

#[tokio::test]
async fn a_moderator_pins_a_message_and_everybody_reads_that_it_happened() {
    let place = Place::new(Permissions::MANAGE_MESSAGES).await;
    let path = format!("/api/channels/{}/pins", place.text);
    let message = place.write(&place.bob, &place.text, "rules").await;
    let mut bob = place.bob.connect().await;

    let pinned = place
        .moderator
        .post(&path, &json!({ "messageId": message }))
        .await;
    let again = place
        .moderator
        .post(&path, &json!({ "messageId": message }))
        .await;

    assert_eq!((pinned.status, again.status), (201, 200));
    assert_eq!(pinned.json(), again.json());
    let pin = &pinned.json()["pin"];
    assert_eq!(
        (&pin["channelId"], &pin["messageId"], &pin["pinnedById"]),
        (
            &json!(place.text),
            &json!(message),
            &json!(place.moderator.id)
        )
    );
    let events = heard(&mut bob).await;
    assert_eq!(types(&events), ["message_pinned"]);
    let notice = &events[0]["systemMessage"];
    assert_eq!(events[0]["createdAt"], pin["createdAt"]);
    assert_eq!(
        (&notice["type"], &notice["createdAt"], &notice["userId"]),
        (
            &json!("system"),
            &pin["createdAt"],
            &json!(place.moderator.id)
        )
    );
    let content: Value = serde_json::from_str(notice["content"].as_str().unwrap()).unwrap();
    assert_eq!(
        content,
        json!({ "event": "message_pinned", "messageId": message })
    );
}

#[tokio::test]
async fn pins_are_listed_oldest_first_with_what_was_seen() {
    let place = Place::new(NONE).await;
    let path = format!("/api/channels/{}/pins", place.text);
    for content in ["one", "two"] {
        let message = place.write(&place.owner, &place.text, content).await;
        place
            .owner
            .post(&path, &json!({ "messageId": message }))
            .await
            .ok();
    }
    let mut tab = place.bob.connect().await;

    let before = place.bob.get(&path).await;
    let ack = |seen_at: Value| json!({ "seenAt": seen_at });
    let see = format!("{path}/ack");
    let seen = place.bob.post(&see, &ack(json!(100))).await.ok();
    let back = place.bob.post(&see, &ack(json!(50))).await.ok();
    let future = place
        .bob
        .post(&see, &ack(json!(9_007_199_254_740_991_i64)))
        .await
        .ok();
    let after = place.bob.get(&path).await.ok();

    assert_eq!(messages(&before), ["one", "two"]);
    assert_eq!(before.json()["seenAt"], Value::Null);
    assert_eq!((&seen, &back), (&ack(json!(100)), &ack(json!(100))));
    assert!(future["seenAt"].as_i64().unwrap() <= veyvox_services::clock::now());
    assert_eq!(after["seenAt"], future["seenAt"]);
    let events = heard(&mut tab).await;
    assert_eq!(types(&events), ["pins_ack"; 3]);
    assert_eq!(events[0]["channelId"], json!(place.text));
    for wrong in [json!(-1), json!(1.5), json!("1"), Value::Null] {
        assert_eq!(
            place.bob.post(&see, &ack(wrong)).await.refusal(),
            refused(400, "validation_failed")
        );
    }
}

#[tokio::test]
async fn who_may_not_neither_reads_nor_changes_pins() {
    let place = Place::new(Permissions::MANAGE_MESSAGES).await;
    let message = place.write(&place.owner, &place.text, "x").await;
    let body = json!({ "messageId": message });
    let path = format!("/api/channels/{}/pins", place.text);

    let pin = place.bob.post(&path, &body).await;
    place.owner.post(&path, &body).await.ok();
    let unpin = place.bob.delete(&format!("{path}/{message}")).await;
    place.hide(&place.text).await;
    let list = place.bob.get(&path).await;
    let see = place
        .bob
        .post(&format!("{path}/ack"), &json!({ "seenAt": 1 }))
        .await;

    for answer in [pin, unpin, list, see] {
        assert_eq!(answer.refusal(), refused(403, "missing_permission"));
    }
}

#[tokio::test]
async fn whoever_pinned_a_message_can_unpin_it() {
    let place = Place::new(Permissions::MANAGE_MESSAGES).await;
    let path = format!("/api/channels/{}/pins", place.text);
    let message = place.write(&place.bob, &place.text, "x").await;
    place
        .moderator
        .post(&path, &json!({ "messageId": message }))
        .await
        .ok();
    place
        .sql(format!(
            "UPDATE roles SET permissions = 0 WHERE id = {}",
            place.role
        ))
        .await;
    let mut bob = place.bob.connect().await;

    let gone = format!("{path}/{message}");
    place.moderator.delete(&gone).await.ok();

    assert_eq!(
        heard(&mut bob).await,
        [json!({ "type": "message_unpinned", "channelId": place.text, "messageId": message })]
    );
    assert_eq!(
        place.moderator.delete(&gone).await.refusal(),
        refused(404, "pin_not_found")
    );
}

#[tokio::test]
async fn only_what_people_wrote_in_this_text_channel_is_pinned() {
    let place = Place::new(NONE).await;
    let path = format!("/api/channels/{}/pins", place.text);
    let message = place.write(&place.owner, &place.text, "x").await;
    let elsewhere = place.write(&place.owner, &place.voice, "x").await;
    place
        .owner
        .post(&path, &json!({ "messageId": message }))
        .await
        .ok();
    let notice = place
        .number("SELECT id FROM messages WHERE type = 'system'".to_owned())
        .await;

    for (body, status, code) in [
        (json!({ "messageId": elsewhere }), 404, "message_not_found"),
        (json!({ "messageId": "x" }), 404, "message_not_found"),
        (json!({}), 404, "message_not_found"),
        (
            json!({ "messageId": notice.to_string() }),
            400,
            "validation_failed",
        ),
    ] {
        assert_eq!(
            place.owner.post(&path, &body).await.refusal(),
            refused(status, code)
        );
    }
    let voice = format!("/api/channels/{}/pins", place.voice);
    let answers = [
        place.owner.get(&voice).await,
        place
            .owner
            .post(&voice, &json!({ "messageId": elsewhere }))
            .await,
    ];
    for answer in answers {
        assert_eq!(answer.refusal(), refused(404, "channel_not_found"));
    }
}

#[tokio::test]
async fn a_channel_has_fifty_pins() {
    let place = Place::new(NONE).await;
    place
        .sql(format!(
            "WITH RECURSIVE n (i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 50) \
             INSERT INTO messages (id, conversation_id, user_id, content, created_at) \
             SELECT i, {}, {}, 'x', 0 FROM n; \
             INSERT INTO pins (id, conversation_id, message_id, created_at) \
             SELECT id, conversation_id, id, 0 FROM messages",
            place.text, place.owner.id
        ))
        .await;
    let message = place.write(&place.owner, &place.text, "x").await;

    let answer = place
        .owner
        .post(
            &format!("/api/channels/{}/pins", place.text),
            &json!({ "messageId": message }),
        )
        .await;

    assert_eq!(answer.refusal(), refused(409, "pin_limit_reached"));
    assert_eq!(answer.json()["details"]["max"], 50);
}

#[tokio::test]
async fn pinning_too_fast_is_slowed_down() {
    let place = Place::new(NONE).await;
    let path = format!("/api/channels/{}/pins", place.text);
    place
        .sql(format!(
            "WITH RECURSIVE n (i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 15) \
             INSERT INTO messages (id, conversation_id, user_id, content, created_at) \
             SELECT i, {}, {}, 'x', 0 FROM n",
            place.text, place.owner.id
        ))
        .await;

    let mut refusal = None;
    for id in 1..=15 {
        let answer = place
            .owner
            .post(&path, &json!({ "messageId": id.to_string() }))
            .await;
        if answer.status != 201 {
            refusal = Some(answer.refusal());
            break;
        }
    }

    assert_eq!(refusal, Some(refused(429, "rate_limited")));
}

#[tokio::test]
async fn everybody_in_a_direct_conversation_pins_and_unpins() {
    let place = Place::new(NONE).await;
    let dm = place.dm(&[&place.owner, &place.bob]).await;
    let path = format!("/api/dm/{dm}/pins");
    let message = place.write_dm(&place.owner, &dm, "hello").await;
    let mut owner = place.owner.connect().await;

    let pinned = place
        .bob
        .post(&path, &json!({ "messageId": message }))
        .await;
    let list = place.owner.get(&path).await;
    place.owner.delete(&format!("{path}/{message}")).await.ok();
    let unpinned = place.owner.delete(&format!("{path}/{message}")).await;

    assert_eq!(pinned.status, 201);
    assert_eq!(messages(&list), ["hello"]);
    assert_eq!(list.json()["pins"][0]["message"]["dmChannelId"], json!(dm));
    assert_eq!(unpinned.refusal(), refused(404, "pin_not_found"));
    let events = heard(&mut owner).await;
    assert_eq!(types(&events), ["message_pinned", "message_unpinned"]);
    assert_eq!(events[0]["systemMessage"]["dmChannelId"], json!(dm));
    let ready = place.owner.connect().await.ready;
    assert_eq!(ready["unreadCounts"][&dm], 0, "a pin is not unread");
}

#[tokio::test]
async fn pins_of_a_direct_conversation_are_for_who_is_in_it() {
    let place = Place::new(NONE).await;
    let dm = place.dm(&[&place.owner, &place.bob]).await;
    let message = place.write_dm(&place.owner, &dm, "hello").await;
    let path = format!("/api/dm/{dm}/pins");
    let body = json!({ "messageId": message });
    let outsider = &place.moderator;

    for answer in [
        outsider.get(&path).await,
        outsider.post(&path, &body).await,
        outsider.delete(&format!("{path}/{message}")).await,
        outsider
            .post(&format!("{path}/ack"), &json!({ "seenAt": 1 }))
            .await,
    ] {
        assert_eq!(answer.refusal(), refused(403, "not_dm_member"));
    }
    let as_channel = place.owner.get(&format!("/api/channels/{dm}/pins")).await;
    assert_eq!(as_channel.refusal(), refused(404, "channel_not_found"));
}

#[tokio::test]
async fn a_conversation_with_a_deleted_account_keeps_its_pins_as_they_are() {
    let place = Place::new(NONE).await;
    let pair = place.dm(&[&place.owner, &place.bob]).await;
    let group = place
        .dm(&[&place.owner, &place.bob, &place.moderator])
        .await;
    let in_pair = place.write_dm(&place.owner, &pair, "hello").await;
    let in_group = place.write_dm(&place.owner, &group, "hello").await;
    place.delete_account(&place.bob).await;
    place.delete_account(&place.moderator).await;

    let pin = |dm: &str, message: &str| {
        let (path, body) = (
            format!("/api/dm/{dm}/pins"),
            json!({ "messageId": message }),
        );
        let owner = place.owner.clone();
        async move { owner.post(&path, &body).await }
    };

    assert_eq!(pin(&pair, &in_pair).await.refusal().1, "recipient_deleted");
    assert_eq!(pin(&group, &in_group).await.status, 201);
    place.owner.get(&format!("/api/dm/{pair}/pins")).await.ok();
}
