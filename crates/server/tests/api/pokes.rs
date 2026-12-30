//! Poking somebody.

use serde_json::{Value, json};
use veyvox_domain::permissions::Permissions;

use crate::{
    common::{Person, Socket},
    place::{Place, heard, types},
};

const NONE: Permissions = Permissions::empty();

async fn poke(socket: &mut Socket, channel: &str, target: &Person) {
    socket
        .send(&json!({ "type": "channel_poke", "channelId": channel, "targetUserId": target.id }))
        .await;
}

#[tokio::test]
async fn a_poke_is_read_by_everybody_and_unread_for_nobody() {
    let place = Place::new(NONE).await;
    place
        .sql(format!(
            "UPDATE space_members SET nickname = 'Bobby' WHERE user_id = {}",
            place.bob.id
        ))
        .await;
    let (mut owner, mut other) = (place.owner.connect().await, place.moderator.connect().await);
    heard(&mut other).await;

    poke(&mut owner, &place.text, &place.bob).await;

    let event = owner.wait_for("channel_poke").await;
    let message = &event["message"];
    assert_eq!(
        (&message["type"], &message["userId"], &message["channelId"]),
        (&json!("system"), &json!(place.owner.id), &json!(place.text))
    );
    let content: Value = serde_json::from_str(message["content"].as_str().unwrap()).unwrap();
    assert_eq!(
        content,
        json!({ "event": "channel_poke", "targetUserId": place.bob.id, "targetDisplayName": "Bobby" })
    );
    // Only when the next of the owner is answered, everybody has been told.
    heard(&mut owner).await;
    assert_eq!(types(&heard(&mut other).await), ["channel_poke"]);
    let ready = place.bob.connect().await.ready;
    assert_eq!(ready["unreadCounts"][&place.text], 0);
}

#[tokio::test]
async fn a_poke_needs_a_channel_that_both_see() {
    let place = Place::new(NONE).await;
    place
        .set(
            &place.owner,
            &place.voice,
            "role",
            &place.id,
            NONE,
            Permissions::SEND_MESSAGES,
        )
        .await
        .ok();
    place
        .set(
            &place.owner,
            &place.text,
            "member",
            &place.moderator.id,
            NONE,
            Permissions::VIEW_CHANNEL,
        )
        .await
        .ok();
    let mut bob = place.bob.connect().await;
    let mut moderator = place.moderator.connect().await;

    for (channel, target, code) in [
        (place.voice.as_str(), &place.owner, "missing_permission"),
        (
            place.text.as_str(),
            &place.moderator,
            "poke_target_no_access",
        ),
        (place.text.as_str(), &place.admin, "member_not_found"),
        ("1", &place.owner, "channel_not_found"),
    ] {
        poke(&mut bob, channel, target).await;
        assert_eq!(bob.wait_for("error").await["code"], code);
    }
    poke(&mut moderator, &place.text, &place.bob).await;
    assert_eq!(
        moderator.wait_for("error").await["code"],
        "channel_not_found"
    );
}

#[tokio::test]
async fn five_pokes_a_minute_are_enough_and_refused_ones_do_not_count() {
    let place = Place::new(NONE).await;
    let mut owner = place.owner.connect().await;
    for _ in 0..6 {
        poke(&mut owner, &place.text, &place.admin).await;
    }
    for _ in 0..6 {
        poke(&mut owner, &place.text, &place.bob).await;
    }

    let mut events = heard(&mut owner).await;
    while types(&events).len() < 12 {
        events.extend(heard(&mut owner).await);
    }

    let codes: Vec<_> = events[..6].iter().map(|event| &event["code"]).collect();
    assert_eq!(codes, ["member_not_found"; 6]);
    assert_eq!(types(&events[6..11]), ["channel_poke"; 5]);
    assert_eq!(events[11]["code"], "rate_limited");
}
