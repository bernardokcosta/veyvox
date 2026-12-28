//! Channels, categories and their order.

use rstest::rstest;
use serde_json::{Value, json};
use veyvox_domain::permissions::Permissions;

use crate::place::{Place, heard, id_of, types};

const NONE: Permissions = Permissions::empty();

fn refused(code: &str) -> (u16, String) {
    (400, code.to_owned())
}

fn ids(channels: &Value) -> Vec<&str> {
    channels
        .as_array()
        .unwrap()
        .iter()
        .map(|channel| channel["id"].as_str().unwrap())
        .collect()
}

#[tokio::test]
async fn a_new_channel_comes_last_and_everybody_hears_of_it() {
    let place = Place::new(Permissions::MANAGE_CHANNELS).await;
    let mut socket = place.bob.connect().await;

    let channel = place
        .moderator
        .post(
            &format!("/api/spaces/{}/channels", place.id),
            &json!({
                "name": " New  Things ", "type": "text", "topic": "a\r\nb",
                "categoryId": place.text_category,
            }),
        )
        .await;
    let event = socket.wait_for("channel_created").await;

    assert_eq!(channel.status, 201);
    let channel = channel.json();
    assert_eq!(
        (
            &channel["name"],
            &channel["topic"],
            &channel["position"],
            &channel["isPrivate"]
        ),
        (
            &json!("new-things"),
            &json!("a\nb"),
            &json!(1),
            &json!(false)
        )
    );
    assert_eq!(event["spaceId"], json!(place.id));
    assert_eq!(event["channel"]["id"], channel["id"]);
    let allows = |own: &Value| {
        own.as_str()
            .unwrap()
            .parse::<u64>()
            .map(Permissions::from_bits_retain)
            .unwrap()
            .contains(Permissions::MANAGE_CHANNELS)
    };
    assert!(allows(&channel["myPermissions"]));
    assert!(!allows(&event["channel"]["myPermissions"]));
}

#[tokio::test]
async fn a_channel_in_a_hidden_category_is_hidden_from_the_start() {
    let place = Place::new(NONE).await;
    place
        .owner
        .put(
            &format!("/api/categories/{}/overrides", place.text_category),
            &json!({ "targetType": "role", "targetId": place.id, "deny": Permissions::VIEW_CHANNEL }),
        )
        .await
        .ok();
    let mut socket = place.bob.connect().await;

    place
        .owner
        .post(
            &format!("/api/spaces/{}/channels", place.id),
            &json!({ "name": "x", "type": "text", "categoryId": place.text_category }),
        )
        .await
        .ok();

    assert_eq!(heard(&mut socket).await, Vec::<Value>::new());
}

#[rstest]
#[case::without_a_name(json!({ "type": "text" }), "channel_name_required")]
#[case::blank(json!({ "type": "text", "name": "  " }), "channel_name_length")]
#[case::long(json!({ "type": "text", "name": "x".repeat(101) }), "channel_name_length")]
#[case::without_a_kind(json!({ "name": "x" }), "channel_type_invalid")]
#[case::of_another_kind(json!({ "name": "x", "type": "forum" }), "channel_type_invalid")]
#[case::long_topic(json!({ "name": "x", "type": "text", "topic": "x".repeat(1025) }), "channel_topic_length")]
#[case::wrong_topic(json!({ "name": "x", "type": "text", "topic": 7 }), "validation_failed")]
#[case::nowhere(json!({ "name": "x", "type": "text", "categoryId": "1" }), "category_not_in_space")]
#[tokio::test]
async fn a_channel_that_is_not_all_right_is_not_made(#[case] body: Value, #[case] code: &str) {
    let place = Place::new(NONE).await;

    let answer = place
        .owner
        .post(&format!("/api/spaces/{}/channels", place.id), &body)
        .await;

    assert_eq!(answer.refusal(), refused(code));
}

#[tokio::test]
async fn only_who_manages_channels_changes_them() {
    let place = Place::new(NONE).await;
    let bob = &place.bob;
    let layout = json!({ "channels": [], "categories": [] });
    let name = json!({ "name": "x", "type": "text" });

    let space = format!("/api/spaces/{}", place.id);
    let channel = format!("/api/channels/{}", place.text);
    let category = format!("/api/categories/{}", place.text_category);
    let answers = [
        bob.post(&format!("{space}/channels"), &name).await,
        bob.post(&format!("{space}/categories"), &name).await,
        bob.patch(&format!("{space}/channel-layout"), &layout).await,
        bob.patch(&channel, &name).await,
        bob.delete(&channel).await,
        bob.patch(&category, &name).await,
        bob.delete(&category).await,
    ];

    for answer in answers {
        assert_eq!(answer.refusal(), (403, "missing_permission".to_owned()));
        assert_eq!(answer.json()["details"]["permission"], "MANAGE_CHANNELS");
    }
}

#[tokio::test]
async fn what_does_not_exist_is_not_found() {
    let place = Place::new(NONE).await;
    let owner = &place.owner;
    let body = json!({ "name": "x", "type": "text" });

    let not_found = |code: &str| (404, code.to_owned());
    for (answer, code) in [
        (owner.get("/api/spaces/1/channels").await, "space_not_found"),
        (
            owner.post("/api/spaces/1/channels", &body).await,
            "space_not_found",
        ),
        (
            owner.post("/api/spaces/1/categories", &body).await,
            "space_not_found",
        ),
        (
            owner.patch("/api/channels/1", &body).await,
            "channel_not_found",
        ),
        (owner.delete("/api/channels/x").await, "channel_not_found"),
        (
            owner.get("/api/channels/1/viewers").await,
            "channel_not_found",
        ),
        (
            owner.patch("/api/categories/1", &body).await,
            "category_not_found",
        ),
        (
            owner.delete("/api/categories/1").await,
            "category_not_found",
        ),
    ] {
        assert_eq!(answer.refusal(), not_found(code));
    }
}

#[tokio::test]
async fn the_list_has_only_the_channels_somebody_sees() {
    let place = Place::new(NONE).await;
    let path = format!("/api/spaces/{}/channels", place.id);
    place.hide(&place.text).await;

    assert_eq!(ids(&place.owner.get(&path).await.ok()).len(), 2);
    assert_eq!(ids(&place.bob.get(&path).await.ok()), [&place.voice]);
    assert_eq!(
        place.admin.get(&path).await.refusal(),
        (403, "not_space_member".to_owned())
    );
}

#[tokio::test]
async fn a_change_of_a_channel_reaches_who_sees_it() {
    let place = Place::new(NONE).await;
    place.hide(&place.voice).await;
    let (mut owner, mut bob) = (place.owner.connect().await, place.bob.connect().await);
    let path = |id: &str| format!("/api/channels/{id}");

    let voice = place
        .owner
        .patch(
            &path(&place.voice),
            &json!({ "name": "Lounge", "voiceBitrateKbps": 256, "topic": null }),
        )
        .await
        .ok();
    let text = place
        .owner
        .patch(
            &path(&place.text),
            &json!({ "topic": " hi ", "position": 4 }),
        )
        .await
        .ok();

    assert_eq!(
        (
            &voice["name"],
            &voice["voiceBitrateKbps"],
            &voice["isPrivate"]
        ),
        (&json!("lounge"), &json!(256), &json!(true))
    );
    assert_eq!(
        (&text["name"], &text["topic"], &text["position"]),
        (&json!("general"), &json!("hi"), &json!(4))
    );
    assert_eq!(types(&heard(&mut owner).await), ["channel_updated"; 2]);
    let events = heard(&mut bob).await;
    assert_eq!(types(&events), ["channel_updated"]);
    assert_eq!(events[0]["channel"]["id"], json!(place.text));
}

#[rstest]
#[case::nothing(json!({}), "no_fields_to_update")]
#[case::blank_name(json!({ "name": "" }), "channel_name_length")]
#[case::before_the_first(json!({ "position": -1 }), "position_invalid")]
#[case::bitrate_of_a_text_channel(json!({ "voiceBitrateKbps": 64 }), "voice_bitrate_text_channel")]
#[case::nowhere(json!({ "categoryId": "1" }), "category_not_in_space")]
#[tokio::test]
async fn a_change_that_is_not_all_right_is_refused(#[case] body: Value, #[case] code: &str) {
    let place = Place::new(NONE).await;

    let answer = place
        .owner
        .patch(&format!("/api/channels/{}", place.text), &body)
        .await;

    assert_eq!(answer.refusal(), refused(code));
}

#[tokio::test]
async fn a_voice_channel_has_one_of_three_qualities() {
    let place = Place::new(NONE).await;
    let path = format!("/api/channels/{}", place.voice);

    let answer = place
        .owner
        .patch(&path, &json!({ "voiceBitrateKbps": 100 }))
        .await;

    assert_eq!(answer.refusal(), refused("voice_bitrate_invalid"));
    assert_eq!(answer.json()["details"]["allowed"], "64, 128, 256");
}

#[tokio::test]
async fn moving_a_channel_into_a_hidden_category_hides_it_and_back_shows_it() {
    let place = Place::new(NONE).await;
    place
        .owner
        .put(
            &format!("/api/categories/{}/overrides", place.voice_category),
            &json!({ "targetType": "role", "targetId": place.id, "deny": Permissions::VIEW_CHANNEL }),
        )
        .await
        .ok();
    let message = place.write(&place.owner, &place.text, "hello").await;
    let mut socket = place.bob.connect().await;
    let path = format!("/api/channels/{}", place.text);

    place
        .owner
        .patch(&path, &json!({ "categoryId": place.voice_category }))
        .await
        .ok();
    let gone = heard(&mut socket).await;
    place
        .owner
        .patch(&path, &json!({ "categoryId": null }))
        .await
        .ok();
    let back = socket.next().await.unwrap();
    let counts = socket.wait_for("channel_unread_count").await;

    assert_eq!(
        gone,
        [json!({ "type": "channel_deleted", "channelId": place.text, "spaceId": place.id })]
    );
    assert_eq!(back["type"], "channel_created");
    assert_eq!(back["channel"]["categoryId"], Value::Null);
    assert_eq!(counts["counts"][&place.text], 1, "{message}");
}

#[tokio::test]
async fn a_deleted_channel_takes_everything_with_it() {
    let place = Place::new(NONE).await;
    place.hide(&place.voice).await;
    let message = place.write(&place.bob, &place.text, "hello").await;
    let uploads = place.server.directory.path().join("uploads");
    std::fs::create_dir_all(&uploads).unwrap();
    for file in ["file.png", "robot.png", "other.png"] {
        std::fs::write(uploads.join(file), "x").unwrap();
    }
    place
        .sql(format!(
            "INSERT INTO attachments (id, message_id, filename, original_name, mimetype, size, created_at) \
             VALUES (1, {message}, 'file.png', 'a.png', 'image/png', 1, 0); \
             INSERT INTO webhooks (id, channel_id, issuer_id, name, avatar, token_hash, created_at) VALUES \
             (2, {1}, {0}, 'a', 'robot.png', 'h', 0), (3, {1}, {0}, 'b', 'https://example.com/other.png', 'h', 0); \
             INSERT INTO read_states (user_id, conversation_id, last_read_message_id, updated_at) \
             VALUES ({0}, {1}, {message}, 0)",
            place.bob.id, place.text,
        ))
        .await;
    let mut socket = place.bob.connect().await;

    for channel in [&place.voice, &place.text] {
        let path = format!("/api/channels/{channel}");
        assert_eq!(
            place.owner.delete(&path).await.ok(),
            json!({ "success": true })
        );
        assert_eq!(
            place.owner.delete(&path).await.refusal().1,
            "channel_not_found"
        );
    }

    assert_eq!(
        heard(&mut socket).await,
        [json!({ "type": "channel_deleted", "channelId": place.text, "spaceId": place.id })]
    );
    for table in [
        "channels",
        "messages",
        "attachments",
        "read_states",
        "channel_overrides",
    ] {
        let sql = format!("SELECT count(*) FROM {table}");
        assert_eq!(place.number(sql).await, 0, "{table}");
    }
    for _ in 0..100 {
        if !uploads.join("file.png").exists() && !uploads.join("robot.png").exists() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    assert!(!uploads.join("file.png").exists());
    assert!(!uploads.join("robot.png").exists());
    assert!(uploads.join("other.png").exists());
}

#[tokio::test]
async fn the_viewers_are_who_sees_a_text_channel_and_who_can_enter_a_voice_channel() {
    let place = Place::new(NONE).await;
    place.hide(&place.text).await;
    place
        .set(
            &place.owner,
            &place.text,
            "member",
            &place.moderator.id,
            Permissions::VIEW_CHANNEL,
            NONE,
        )
        .await
        .ok();
    place
        .set(
            &place.owner,
            &place.voice,
            "member",
            &place.bob.id,
            NONE,
            Permissions::CONNECT,
        )
        .await
        .ok();
    let path = |id: &str| format!("/api/channels/{id}/viewers");
    let expected = json!([place.owner.id, place.moderator.id]);

    let text = place.moderator.get(&path(&place.text)).await.ok();
    let voice = place.bob.get(&path(&place.voice)).await.ok();
    let refused = place.bob.get(&path(&place.text)).await;

    assert_eq!(
        text,
        json!({ "channelId": place.text, "userIds": expected })
    );
    assert_eq!(voice["userIds"], expected);
    assert_eq!(refused.refusal(), (403, "missing_permission".to_owned()));
}

#[tokio::test]
async fn a_category_is_made_changed_and_deleted_and_its_channels_stay() {
    let place = Place::new(Permissions::MANAGE_CHANNELS).await;
    let mut socket = place.bob.connect().await;

    let made = place
        .moderator
        .post(
            &format!("/api/spaces/{}/categories", place.id),
            &json!({ "name": " Fun Things " }),
        )
        .await;
    assert_eq!(made.status, 201);
    let made = made.json();
    let changed = place
        .moderator
        .patch(
            &format!("/api/categories/{}", id_of(&made)),
            &json!({ "name": "Games", "position": 0 }),
        )
        .await
        .ok();
    place
        .moderator
        .delete(&format!("/api/categories/{}", place.text_category))
        .await
        .ok();

    assert_eq!(
        (&made["name"], &made["position"], &made["isPrivate"]),
        (&json!("Fun Things"), &json!(2), &json!(false))
    );
    assert_eq!(
        (&changed["name"], &changed["position"]),
        (&json!("Games"), &json!(0))
    );
    let events = heard(&mut socket).await;
    assert_eq!(
        types(&events),
        [
            "category_created",
            "category_updated",
            "category_deleted",
            "channel_layout_updated"
        ]
    );
    let channels = &events[3]["channels"];
    assert_eq!(ids(channels), [&place.text, &place.voice]);
    assert_eq!(channels[0]["categoryId"], Value::Null);
}

#[rstest]
#[case::without_a_name(json!({}), json!({}), "category_name_required", "no_fields_to_update")]
#[case::blank(json!({ "name": " " }), json!({ "name": " " }), "category_name_required", "category_name_length")]
#[case::long(json!({ "name": "x".repeat(101) }), json!({ "name": "x".repeat(101) }), "category_name_length", "category_name_length")]
#[case::before_the_first(json!({ "name": 1 }), json!({ "position": -1 }), "validation_failed", "position_invalid")]
#[tokio::test]
async fn a_category_that_is_not_all_right_is_refused(
    #[case] new: Value,
    #[case] change: Value,
    #[case] not_made: &str,
    #[case] not_changed: &str,
) {
    let place = Place::new(NONE).await;
    let space = format!("/api/spaces/{}/categories", place.id);
    let category = format!("/api/categories/{}", place.text_category);

    let made = place.owner.post(&space, &new).await;
    let changed = place.owner.patch(&category, &change).await;

    assert_eq!(made.refusal(), refused(not_made));
    assert_eq!(changed.refusal(), refused(not_changed));
}

#[tokio::test]
async fn a_new_order_shows_everybody_only_what_they_see() {
    let place = Place::new(NONE).await;
    place.hide(&place.voice).await;
    let (mut owner, mut bob) = (place.owner.connect().await, place.bob.connect().await);

    place
        .owner
        .patch(
            &format!("/api/spaces/{}/channel-layout", place.id),
            &json!({
                "channels": [
                    { "id": place.voice, "position": 0, "categoryId": place.text_category },
                    { "id": place.text, "position": 1, "categoryId": null },
                ],
                "categories": [{ "id": place.text_category, "position": 7 }],
            }),
        )
        .await
        .ok();

    let of_owner = owner.wait_for("channel_layout_updated").await;
    let of_bob = bob.wait_for("channel_layout_updated").await;
    assert_eq!(ids(&of_owner["channels"]), [&place.voice, &place.text]);
    assert_eq!(
        of_owner["channels"][0]["categoryId"],
        json!(place.text_category)
    );
    assert_eq!(of_owner["channels"][0]["isPrivate"], true);
    assert_eq!(ids(&of_bob["channels"]), [&place.text]);
    assert!(!of_bob.to_string().contains(&place.voice));
    assert_eq!(of_bob["categories"][1]["position"], 7);
}

#[tokio::test]
async fn moving_a_channel_in_the_order_changes_who_sees_it() {
    let place = Place::new(NONE).await;
    place
        .owner
        .put(
            &format!("/api/categories/{}/overrides", place.voice_category),
            &json!({ "targetType": "role", "targetId": place.id, "deny": Permissions::VIEW_CHANNEL }),
        )
        .await
        .ok();
    let mut socket = place.bob.connect().await;

    place
        .owner
        .patch(
            &format!("/api/spaces/{}/channel-layout", place.id),
            &json!({
                "channels": [{ "id": place.text, "position": 0, "categoryId": place.voice_category }],
                "categories": [],
            }),
        )
        .await
        .ok();

    let layout = socket.wait_for("channel_layout_updated").await;
    assert_eq!(layout["channels"], json!([]));
    let read = place
        .bob
        .get(&format!("/api/channels/{}/messages", place.text))
        .await;
    assert_eq!(read.status, 403);
}

#[tokio::test]
async fn an_order_that_is_not_all_right_changes_nothing() {
    let place = Place::new(NONE).await;
    let path = format!("/api/spaces/{}/channel-layout", place.id);
    let text = |position: i64, category: Value| json!({ "id": place.text, "position": position, "categoryId": category });

    for (channels, categories, code) in [
        (Value::Null, json!([]), "layout_arrays_required"),
        (json!([]), Value::Null, "layout_arrays_required"),
        (
            json!([text(3, Value::Null), { "id": "1", "position": 0, "categoryId": null }]),
            json!([]),
            "channel_not_in_space",
        ),
        (
            json!([text(-1, Value::Null)]),
            json!([]),
            "position_invalid",
        ),
        (
            json!([text(3, json!("1"))]),
            json!([]),
            "category_not_in_space",
        ),
        (
            json!([text(3, Value::Null)]),
            json!([{ "id": "1", "position": 0 }]),
            "category_not_in_space",
        ),
        (
            json!([text(3, Value::Null)]),
            json!([{ "id": place.text_category, "position": -1 }]),
            "position_invalid",
        ),
    ] {
        let answer = place
            .owner
            .patch(
                &path,
                &json!({ "channels": channels, "categories": categories }),
            )
            .await;
        assert_eq!(answer.refusal(), refused(code));
    }

    let channels = place
        .owner
        .get(&format!("/api/spaces/{}/channels", place.id))
        .await
        .ok();
    assert_eq!(channels[0]["position"], 0);
    assert_eq!(channels[0]["categoryId"], json!(place.text_category));
}
