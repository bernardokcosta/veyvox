//! Messages somebody keeps for themselves.

use serde_json::{Value, json};
use veyvox_domain::permissions::Permissions;

use crate::{
    common::{Answer, Person},
    place::{Place, heard},
};

const NONE: Permissions = Permissions::empty();

fn path(kind: &str, message: &str) -> String {
    format!("/api/bookmarks/{kind}/{message}")
}

async fn save(person: &Person, kind: &str, message: &str) -> Answer {
    person.put(&path(kind, message), &json!({})).await
}

async fn list(person: &Person) -> Vec<Value> {
    person.get("/api/bookmarks").await.ok()["items"]
        .as_array()
        .unwrap()
        .clone()
}

#[tokio::test]
async fn a_bookmark_is_a_copy_that_only_its_owner_hears_of() {
    let place = Place::new(NONE).await;
    let message = place.write(&place.owner, &place.text, "keep this").await;
    let (mut tab, mut owner) = (place.bob.connect().await, place.owner.connect().await);

    let saved = save(&place.bob, "channel", &message).await;
    let again = save(&place.bob, "channel", &message).await;

    assert_eq!((saved.status, again.status), (201, 200));
    let bookmark = saved.json();
    assert_eq!(bookmark, again.json());
    let expected = json!({
        "id": bookmark["id"], "kind": "channel", "messageId": message, "channelId": place.text,
        "spaceId": place.id, "content": "keep this", "authorId": place.owner.id, "authorName": "alice",
        "spaceName": "Here", "channelName": "general", "messageCreatedAt": bookmark["messageCreatedAt"],
        "createdAt": bookmark["createdAt"], "attachments": [], "status": "ok",
    });
    assert_eq!(bookmark, expected);
    assert_eq!(
        json!(list(&place.bob).await),
        json!([expected]),
        "the list has the same"
    );
    assert_eq!(list(&place.owner).await, Vec::<Value>::new());
    assert_eq!(
        heard(&mut tab).await,
        [json!({ "type": "bookmark_added", "bookmark": expected })]
    );
    assert_eq!(heard(&mut owner).await, Vec::<Value>::new());
}

#[tokio::test]
async fn a_bookmark_says_what_became_of_the_message() {
    let place = Place::new(NONE).await;
    let message = place.write(&place.owner, &place.text, "keep this").await;
    save(&place.bob, "channel", &message).await.ok();
    let status = async || list(&place.bob).await[0]["status"].clone();

    let edit = json!({ "content": "something else" });
    let original = format!("/api/messages/{message}");
    place.owner.patch(&original, &edit).await.ok();
    assert_eq!(status().await, "edited");
    place.hide(&place.text).await;
    assert_eq!(status().await, "unavailable");
    place.owner.delete(&original).await.ok();
    assert_eq!(status().await, "deleted");

    assert_eq!(list(&place.bob).await[0]["content"], "keep this");
}

#[tokio::test]
async fn deleting_a_bookmark_twice_is_told_once() {
    let place = Place::new(NONE).await;
    let message = place.write(&place.owner, &place.text, "x").await;
    save(&place.bob, "channel", &message).await.ok();
    let mut tab = place.bob.connect().await;

    for _ in 0..2 {
        assert_eq!(
            place.bob.delete(&path("channel", &message)).await.ok(),
            json!({ "success": true })
        );
    }

    assert_eq!(list(&place.bob).await, Vec::<Value>::new());
    assert_eq!(
        heard(&mut tab).await,
        [json!({
            "type": "bookmark_removed", "kind": "channel", "channelId": place.text, "messageId": message,
        })]
    );
}

#[tokio::test]
async fn only_what_somebody_can_read_is_bookmarked() {
    let place = Place::new(NONE).await;
    let message = place.write(&place.owner, &place.text, "x").await;
    let dm = place.dm(&[&place.owner, &place.bob]).await;
    let private = place.write_dm(&place.owner, &dm, "x").await;
    place
        .owner
        .post(
            &format!("/api/channels/{}/pins", place.text),
            &json!({ "messageId": message }),
        )
        .await
        .ok();
    let notice = place
        .number("SELECT id FROM messages WHERE type = 'system'".to_owned())
        .await
        .to_string();
    let not_found = (404, "message_not_found".to_owned());
    let wrong = (400, "validation_failed".to_owned());

    assert_eq!(save(&place.bob, "channel", &notice).await.refusal(), wrong);
    assert_eq!(save(&place.bob, "thing", &message).await.refusal(), wrong);
    place.hide(&place.text).await;
    for (kind, message, person) in [
        ("channel", &message, &place.bob),
        ("dm", &message, &place.owner),
        ("channel", &private, &place.owner),
        ("dm", &private, &place.moderator),
    ] {
        assert_eq!(save(person, kind, message).await.refusal(), not_found);
    }
    assert_eq!(save(&place.bob, "dm", "1").await.refusal(), not_found);
}

#[tokio::test]
async fn a_bookmark_from_a_direct_conversation_names_who_else_was_in_it() {
    let place = Place::new(NONE).await;
    let pair = place.dm(&[&place.owner, &place.bob]).await;
    let group = place
        .dm(&[&place.owner, &place.bob, &place.moderator])
        .await;
    let in_pair = place.write_dm(&place.owner, &pair, "x").await;
    let in_group = place.write_dm(&place.owner, &group, "x").await;

    let of_pair = save(&place.bob, "dm", &in_pair).await.ok();
    let of_group = save(&place.bob, "dm", &in_group).await.ok();
    place
        .sql(format!(
            "UPDATE dm_channels SET name = ' Fun ' WHERE id = {group}"
        ))
        .await;
    let named = save(&place.owner, "dm", &in_group).await.ok();

    assert_eq!(
        (
            &of_pair["spaceId"],
            &of_pair["spaceName"],
            &of_pair["channelName"]
        ),
        (&Value::Null, &Value::Null, &json!("alice"))
    );
    assert_eq!(of_group["channelName"], "alice, mallory");
    assert_eq!(named["channelName"], "Fun");
}

#[tokio::test]
async fn files_are_there_as_long_as_the_message_is() {
    let place = Place::new(NONE).await;
    let message = place.write(&place.owner, &place.text, "x").await;
    let uploads = place.server.directory.path().join("uploads");
    std::fs::create_dir_all(&uploads).unwrap();
    std::fs::write(uploads.join("a.png"), "x").unwrap();
    place
        .sql(format!(
            "INSERT INTO attachments (id, message_id, filename, original_name, mimetype, size, thumbnail_filename, \
             width, created_at) VALUES \
             (1, {message}, 'a.png', 'cat.png', 'image/png', 1, 'a_thumb.webp', 5, 0), \
             (2, {message}, 'b.png', 'dog.png', 'image/png', 1, NULL, 5, 0)"
        ))
        .await;

    let saved = save(&place.bob, "channel", &message).await.ok();
    std::fs::remove_file(uploads.join("a.png")).unwrap();
    let later = list(&place.bob).await;

    let files = &saved["attachments"];
    assert_eq!(
        (
            &files[0]["originalName"],
            &files[0]["state"],
            &files[0]["filename"]
        ),
        (&json!("cat.png"), &json!("available"), &json!("a.png"))
    );
    assert_eq!(files[0]["thumbnailFilename"], Value::Null);
    assert_eq!(
        (
            &files[1]["state"],
            &files[1]["filename"],
            &files[1]["width"]
        ),
        (&json!("gone"), &Value::Null, &json!(5))
    );
    assert_eq!(later[0]["attachments"][0]["state"], "gone");
}

#[tokio::test]
async fn what_a_webhook_said_is_kept_with_its_name() {
    let place = Place::new(NONE).await;
    let card = json!([{
        "id": "1", "messageId": null, "dmMessageId": null, "url": "", "embedType": "webhook",
        "provider": null, "title": "Build", "description": "passed", "image": null, "embedUrl": null,
        "width": null, "height": null, "color": null, "createdAt": 0,
    }]);
    place
        .sql(format!(
            "INSERT INTO messages (id, conversation_id, created_at) VALUES (5, {}, 1); \
             INSERT INTO webhook_messages (message_id, webhook_id, webhook_name, name, mention_role_ids, embeds) \
             VALUES (5, 77, 'CI', 'Robot', '[]', '{card}')",
            place.text
        ))
        .await;

    let saved = save(&place.bob, "channel", "5").await.ok();

    assert_eq!(
        (
            &saved["authorId"],
            &saved["authorName"],
            &saved["content"],
            &saved["status"]
        ),
        (
            &json!("webhook:77"),
            &json!("Robot"),
            &json!("Build \u{2013} passed"),
            &json!("ok")
        )
    );
}

#[tokio::test]
async fn bookmarks_are_read_in_pages_newest_first() {
    let place = Place::new(NONE).await;
    let mut messages = Vec::new();
    for content in ["a", "b", "c"] {
        let message = place.write(&place.owner, &place.text, content).await;
        save(&place.bob, "channel", &message).await.ok();
        messages.push(message);
    }
    // Saved in the same moment, the later one still comes first.
    place
        .sql("UPDATE message_bookmarks SET created_at = 7".to_owned())
        .await;
    let page = |query: String| {
        let bob = place.bob.clone();
        async move { bob.get(&format!("/api/bookmarks?{query}")).await }
    };
    let contents = |page: &Value| -> Vec<String> {
        page["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|item| item["content"].as_str().unwrap().to_owned())
            .collect()
    };

    let first = page("limit=2".to_owned()).await.ok();
    let cursor = first["nextCursor"].as_str().unwrap();
    let second = page(format!("limit=2&cursor={cursor}")).await.ok();
    let keys = place
        .bob
        .get(&format!(
            "/api/bookmarks/keys?kind=channel&channelId={}",
            place.text
        ))
        .await
        .ok();

    assert_eq!(contents(&first), ["c", "b"]);
    assert_eq!(contents(&second), ["a"]);
    assert_eq!(second["nextCursor"], Value::Null);
    assert_eq!(keys, json!(messages));
    for wrong in ["limit=0", "limit=101", "cursor=nonsense"] {
        assert_eq!(
            page(wrong.to_owned()).await.refusal(),
            (400, "validation_failed".to_owned())
        );
    }
    let without = place.bob.get("/api/bookmarks/keys?kind=channel").await;
    assert_eq!(without.refusal(), (400, "validation_failed".to_owned()));
}
