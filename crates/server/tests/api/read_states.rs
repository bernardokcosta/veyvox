//! How far somebody read, and who is writing.

use serde_json::{Value, json};
use veyvox_domain::permissions::Permissions;

use crate::place::{Place, heard, types};

const NONE: Permissions = Permissions::empty();

fn event(kind: &str, channel: &str, message: &str) -> Value {
    json!({ "type": kind, "channelId": channel, "messageId": message })
}

#[tokio::test]
async fn reading_a_channel_is_known_in_every_window() {
    let place = Place::new(NONE).await;
    let first = place.write(&place.owner, &place.text, "one").await;
    let last = place.write(&place.owner, &place.text, "@everyone").await;
    let (mut one, mut two) = (place.bob.connect().await, place.bob.connect().await);
    assert_eq!(one.ready["unreadCounts"][&place.text], 2);
    heard(&mut two).await;

    one.send(&event("channel_ack", &place.text, &first)).await;
    assert_eq!(
        two.wait_for("channel_ack").await,
        event("channel_ack", &place.text, &first)
    );
    let counts = two.wait_for("channel_unread_count").await;
    one.send(&event("channel_ack", &place.text, &last)).await;
    let done = two.wait_for("channel_unread_count").await;

    assert_eq!(counts["counts"], json!({ (place.text.clone()): 1 }));
    assert_eq!(counts["mentionCounts"], json!({ (place.text.clone()): 1 }));
    assert_eq!(done["counts"][&place.text], 0);
    assert_eq!(done["mentionCounts"][&place.text], 0);
}

#[tokio::test]
async fn an_old_window_does_not_make_anything_unread() {
    let place = Place::new(NONE).await;
    let first = place.write(&place.owner, &place.text, "one").await;
    let last = place.write(&place.owner, &place.text, "two").await;
    let mut bob = place.bob.connect().await;

    bob.send(&event("channel_ack", &place.text, &last)).await;
    bob.wait_for("channel_unread_count").await;
    bob.send(&event("channel_ack", &place.text, &first)).await;
    let counts = bob.wait_for("channel_unread_count").await;

    assert_eq!(counts["counts"][&place.text], 0);
}

#[tokio::test]
async fn somebody_can_make_messages_unread_again() {
    let place = Place::new(NONE).await;
    let first = place.write(&place.owner, &place.text, "one").await;
    let last = place.write(&place.owner, &place.text, "two").await;
    let mut bob = place.bob.connect().await;
    bob.send(&event("channel_ack", &place.text, &last)).await;

    for (message, unread) in [(first.as_str(), 1), ("0", 2)] {
        bob.send(&event("mark_unread", &place.text, message)).await;
        assert_eq!(
            bob.wait_for("mark_unread").await,
            event("mark_unread", &place.text, message)
        );
        let counts = bob.wait_for("channel_unread_count").await;
        assert_eq!(counts["counts"][&place.text], unread);
    }
}

#[tokio::test]
async fn deleted_messages_do_not_count_whether_read_or_not() {
    let place = Place::new(NONE).await;
    let first = place.write(&place.owner, &place.text, "one").await;
    let read = place.write(&place.owner, &place.text, "two").await;
    let deleted = place.write(&place.owner, &place.text, "three").await;
    place.write(&place.owner, &place.text, "four").await;
    let mut bob = place.bob.connect().await;
    bob.send(&event("channel_ack", &place.text, &read)).await;
    bob.wait_for("channel_unread_count").await;

    // Also the one that says how far bob read.
    for message in [&first, &read, &deleted] {
        place
            .owner
            .delete(&format!("/api/messages/{message}"))
            .await
            .ok();
    }
    bob.send(&json!({ "type": "unread_count", "channelIds": [place.text] }))
        .await;
    let counts = bob.wait_for("channel_unread_count").await;

    assert_eq!(counts["counts"][&place.text], 1);
    let ready = place.bob.connect().await.ready;
    assert_eq!(ready["unreadCounts"][&place.text], 1);
}

#[tokio::test]
async fn direct_conversations_have_read_states_too() {
    let place = Place::new(NONE).await;
    let dm = place.dm(&[&place.owner, &place.bob]).await;
    let message = place.write_dm(&place.owner, &dm, "x").await;
    let mut bob = place.bob.connect().await;
    assert_eq!(bob.ready["unreadCounts"][&dm], 1);

    bob.send(&event("channel_ack", &dm, &message)).await;
    assert_eq!(bob.wait_for("channel_unread_count").await["counts"][&dm], 0);
    bob.send(&event("mark_unread", &dm, "0")).await;
    assert_eq!(bob.wait_for("channel_unread_count").await["counts"][&dm], 1);
}

#[tokio::test]
async fn reading_where_one_is_not_does_nothing() {
    let place = Place::new(NONE).await;
    let message = place.write(&place.owner, &place.text, "x").await;
    let dm = place.dm(&[&place.owner, &place.moderator]).await;
    place.hide(&place.text).await;
    let mut bob = place.bob.connect().await;

    for channel in [place.text.as_str(), dm.as_str(), "1"] {
        bob.send(&event("channel_ack", channel, &message)).await;
        bob.send(&event("mark_unread", channel, &message)).await;
    }

    assert_eq!(heard(&mut bob).await, Vec::<Value>::new());
    assert_eq!(
        place
            .number("SELECT count(*) FROM read_states".to_owned())
            .await,
        0
    );
}

#[tokio::test]
async fn typing_is_shown_to_others_who_see_the_channel() {
    let place = Place::new(NONE).await;
    place.hide(&place.text).await;
    let (mut owner, mut bob) = (place.owner.connect().await, place.bob.connect().await);
    heard(&mut bob).await;

    owner
        .send(&json!({ "type": "typing_start", "channelId": place.text }))
        .await;
    owner
        .send(&json!({ "type": "typing_start", "channelId": place.voice }))
        .await;

    assert_eq!(heard(&mut owner).await, Vec::<Value>::new());
    assert_eq!(
        heard(&mut bob).await,
        [json!({
            "type": "typing", "channelId": place.voice, "userId": place.owner.id, "username": "alice",
        })]
    );
}

#[tokio::test]
async fn typing_where_one_may_not_write_is_not_shown() {
    let place = Place::new(NONE).await;
    place
        .set(
            &place.owner,
            &place.text,
            "role",
            &place.id,
            NONE,
            Permissions::SEND_MESSAGES,
        )
        .await
        .ok();
    let dm = place.dm(&[&place.owner, &place.moderator]).await;
    let (mut owner, mut bob) = (place.owner.connect().await, place.bob.connect().await);
    heard(&mut owner).await;

    bob.send(&json!({ "type": "typing_start", "channelId": place.text }))
        .await;
    bob.send(&json!({ "type": "dm_typing_start", "dmChannelId": dm }))
        .await;

    assert_eq!(heard(&mut bob).await, Vec::<Value>::new());
    assert_eq!(heard(&mut owner).await, Vec::<Value>::new());
}

#[tokio::test]
async fn typing_in_a_direct_conversation_is_shown_to_the_others() {
    let place = Place::new(NONE).await;
    let dm = place.dm(&[&place.owner, &place.bob]).await;
    let (mut owner, mut bob) = (place.owner.connect().await, place.bob.connect().await);

    bob.send(&json!({ "type": "dm_typing_start", "dmChannelId": dm }))
        .await;

    assert_eq!(types(&heard(&mut bob).await), Vec::<&str>::new());
    assert_eq!(
        heard(&mut owner).await,
        [
            json!({ "type": "dm_typing", "dmChannelId": dm, "userId": place.bob.id, "username": "bob" })
        ]
    );
}
