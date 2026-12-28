//! Webhooks: managing them, and what programs write through them.

use rstest::rstest;
use serde_json::{Value, json};
use veyvox_domain::permissions::Permissions;

use crate::{
    common::{Answer, Person, exchange},
    place::{Place, heard, id_of},
    users::{is_deleted, upload},
};

/// A place whose moderator manages webhooks.
async fn place() -> Place {
    Place::new(Permissions::MANAGE_WEBHOOKS).await
}

fn all(place: &Place) -> String {
    format!("/api/channels/{}/webhooks", place.text)
}

/// A webhook, where it is changed, and its address.
struct Hook {
    id: String,
    item: String,
    url: String,
}

fn hook(place: &Place, issued: &Value) -> Hook {
    let id = id_of(&issued["webhook"]);
    Hook {
        item: format!("{}/{id}", all(place)),
        url: format!("/api/webhooks/{id}/{}", issued["token"].as_str().unwrap()),
        id,
    }
}

/// Makes a webhook of the moderator.
async fn issue(place: &Place) -> Hook {
    let request = json!({ "name": "Deploys" });
    let issued = place.moderator.post(&all(place), &request).await.ok();
    hook(place, &issued)
}

async fn post(place: &Place, url: &str, body: Value) -> Answer {
    place.server.post(url, &body).await
}

/// Posts something and returns the message as people see it.
async fn posted(place: &Place, url: &str, body: Value) -> Value {
    assert_eq!(post(place, url, body).await.status, 204);
    newest(place, &place.owner).await
}

async fn newest(place: &Place, person: &Person) -> Value {
    let path = format!("/api/channels/{}/messages", place.text);
    let messages = person.get(&path).await.ok();
    messages.as_array().unwrap().last().unwrap().clone()
}

#[tokio::test]
async fn a_token_is_shown_once_and_only_its_hash_is_stored() {
    let place = place().await;

    let answer = place
        .moderator
        .post(&all(&place), &json!({ "name": " Deploys " }))
        .await;

    assert_eq!(answer.status, 201);
    assert!(answer.headers.contains("cache-control: no-store"));
    let issued = answer.json();
    let token = issued["token"].as_str().unwrap();
    assert!(token.starts_with("bsw_") && token.len() == 47);
    let webhook = &issued["webhook"];
    assert_eq!(
        webhook,
        &json!({ "id": webhook["id"], "channelId": place.text, "name": "Deploys", "avatar": null,
                 "createdAt": webhook["createdAt"], "active": true })
    );
    let list = place.moderator.get(&all(&place)).await;
    assert_eq!(list.ok(), json!({ "webhooks": [webhook] }));
    assert!(!list.text.contains(token));
    let stored = place.number("SELECT length(token_hash) FROM webhooks".to_owned());
    assert_eq!(stored.await, 64);
}

#[tokio::test]
async fn every_route_needs_to_see_the_channel_and_to_manage_webhooks() {
    let place = place().await;
    let hook = issue(&place).await;
    let attempts = async |person: &Person| {
        let name = json!({ "name": "x" });
        [
            person.get(&all(&place)).await,
            person.post(&all(&place), &name).await,
            person.patch(&hook.item, &name).await,
            person
                .post(&format!("{}/rotate", hook.item), &json!({}))
                .await,
            person.delete(&hook.item).await,
        ]
    };
    let missing = |answers: [Answer; 5]| {
        answers.map(|answer| {
            assert_eq!(answer.refusal(), (403, "missing_permission".into()));
            answer.json()["details"]["permission"].clone()
        })
    };

    assert_eq!(missing(attempts(&place.bob).await), ["MANAGE_WEBHOOKS"; 5]);
    let outsider = place.server.person("eve").await;
    assert_eq!(missing(attempts(&outsider).await), ["VIEW_CHANNEL"; 5]);

    let deny = Permissions::VIEW_CHANNEL;
    place
        .set(
            &place.owner,
            &place.text,
            "member",
            &place.moderator.id,
            Permissions::empty(),
            deny,
        )
        .await
        .ok();
    assert_eq!(
        missing(attempts(&place.moderator).await),
        ["VIEW_CHANNEL"; 5]
    );
    let left = place.number("SELECT count(*) FROM webhooks WHERE name = 'Deploys'".to_owned());
    assert_eq!(left.await, 1);
}

#[tokio::test]
async fn whoever_cannot_write_there_can_change_a_webhook_and_not_have_its_address() {
    let place = place().await;
    let hook = issue(&place).await;
    let deny = Permissions::SEND_MESSAGES;
    place
        .set(
            &place.owner,
            &place.text,
            "member",
            &place.moderator.id,
            Permissions::empty(),
            deny,
        )
        .await
        .ok();

    let name = json!({ "name": "Other" });
    let changed = place.moderator.patch(&hook.item, &name).await;
    let made = place.moderator.post(&all(&place), &name).await;
    let rotate = format!("{}/rotate", hook.item);
    let rotated = place.moderator.post(&rotate, &json!({})).await;

    assert_eq!(changed.ok()["name"], "Other");
    for answer in [made, rotated] {
        assert_eq!(answer.refusal(), (403, "missing_permission".into()));
        assert_eq!(answer.json()["details"]["permission"], "SEND_MESSAGES");
    }
}

#[tokio::test]
async fn a_webhook_belongs_to_one_text_channel_which_has_fifteen() {
    let place = place().await;
    let hook = issue(&place).await;
    let channels = format!("/api/spaces/{}/channels", place.id);
    let request = json!({ "name": "other", "type": "text" });
    let other = id_of(&place.owner.post(&channels, &request).await.ok());

    let from_there = format!("/api/channels/{other}/webhooks/{}", hook.id);
    let elsewhere = place.owner.delete(&from_there).await;
    let voice = format!("/api/channels/{}/webhooks", place.voice);
    let voice = place.owner.get(&voice).await;
    assert_eq!(elsewhere.refusal(), (404, "not_found".into()));
    assert_eq!(voice.refusal(), (404, "channel_not_found".into()));

    for _ in 1..15 {
        issue(&place).await;
    }
    let one_more = place
        .moderator
        .post(&all(&place), &json!({ "name": "x" }))
        .await;
    assert_eq!(one_more.refusal(), (409, "webhook_limit_reached".into()));
    assert_eq!(one_more.json()["details"]["max"], 15);
}

#[rstest]
#[case::blank(" \n ")]
#[case::two_lines("a\nb")]
#[case::long(&"x".repeat(81))]
#[tokio::test]
async fn a_name_is_one_visible_line(#[case] name: &str) {
    let place = place().await;
    let hook = issue(&place).await;
    let request = json!({ "name": name });

    let made = place.moderator.post(&all(&place), &request).await;
    let changed = place.moderator.patch(&hook.item, &request).await;

    assert_eq!(made.refusal(), (400, "invalid_body".into()));
    assert_eq!(changed.refusal(), (400, "invalid_body".into()));
}

#[tokio::test]
async fn an_avatar_is_an_own_upload_and_stays_while_a_message_shows_it() {
    let place = place().await;
    let hook = issue(&place).await;
    upload(&place.server, &place.moderator, "mine.png").await;
    upload(&place.server, &place.bob, "theirs.png").await;
    for avatar in [
        "theirs.png",
        "../mine.png",
        "https://example.com/a.png",
        "missing.png",
        "",
    ] {
        let answer = place
            .moderator
            .patch(&hook.item, &json!({ "avatar": avatar }))
            .await;
        assert_eq!(
            answer.refusal(),
            (400, "avatar_url_invalid".into()),
            "{avatar}"
        );
    }

    let mine = json!({ "avatar": "mine.png" });
    let changed = place.moderator.patch(&hook.item, &mine).await.ok();
    assert_eq!(
        (&changed["avatar"], &changed["name"]),
        (&json!("mine.png"), &json!("Deploys"))
    );
    let message = posted(&place, &hook.url, json!({ "content": "hi" })).await;
    assert_eq!(message["user"]["avatar"], "mine.png");

    let none = json!({ "avatar": null });
    place.moderator.patch(&hook.item, &none).await.ok();
    let file = place.server.app.files.directory().join("mine.png");
    assert!(file.exists());
    let channel = format!("/api/channels/{}", place.text);
    place.owner.delete(&channel).await.ok();
    assert!(is_deleted(&place.server, "mine.png").await);
}

#[tokio::test]
async fn a_wrong_token_is_like_no_webhook_and_a_new_one_ends_the_old() {
    let place = place().await;
    let hook = issue(&place).await;
    let token = hook.url.rsplit('/').next().unwrap();
    for url in [
        format!("{}x", hook.url),
        format!("/api/webhooks/1/{token}"),
        format!("/api/webhooks/x/{token}"),
        format!("/api/webhooks/{}/{}", hook.id, hook.id),
    ] {
        let answer = post(&place, &url, json!({ "content": "x" })).await;
        assert_eq!(answer.refusal(), (404, "not_found".into()), "{url}");
    }

    let rotate = format!("{}/rotate", hook.item);
    let rotated = place.moderator.post(&rotate, &json!({})).await;
    assert_eq!(rotated.status, 200);
    let new = self::hook(&place, &rotated.json());
    let with_old = post(&place, &hook.url, json!({ "content": "x" })).await;
    let with_new = post(&place, &new.url, json!({ "content": "x" })).await;
    assert_eq!(with_old.refusal(), (404, "not_found".into()));
    assert_eq!(with_new.status, 204);
}

#[tokio::test]
async fn an_address_works_as_long_as_whoever_made_it_could_write_there() {
    let place = place().await;
    let hook = issue(&place).await;
    let role = format!(
        "/api/spaces/{}/members/{}/roles/{}",
        place.id, place.moderator.id, place.role
    );
    place.owner.delete(&role).await.ok();

    let refused = post(&place, &hook.url, json!({ "content": "x" })).await;
    assert_eq!(refused.refusal(), (403, "forbidden".into()));
    let list = place.owner.get(&all(&place)).await.ok();
    assert_eq!(list["webhooks"][0]["active"], false);

    let rotate = format!("{}/rotate", hook.item);
    let taken_over = place.owner.post(&rotate, &json!({})).await.ok();
    assert_eq!(taken_over["webhook"]["active"], true);
    let new = self::hook(&place, &taken_over);
    let answer = post(&place, &new.url, json!({ "content": "x" })).await;
    assert_eq!(answer.status, 204);
}

#[tokio::test]
async fn a_message_is_told_to_whoever_sees_the_channel_and_to_nobody_else() {
    let place = place().await;
    let hook = issue(&place).await;
    let eve = place.server.person("eve").await;
    let (mut bob, mut eve) = (place.bob.connect().await, eve.connect().await);
    heard(&mut bob).await;

    let message = posted(&place, &hook.url, json!({ "content": "hi" })).await;

    let told = bob.wait_for("message_created").await;
    assert_eq!(told["message"], message);
    assert_eq!(message["userId"], format!("webhook:{}", hook.id));
    assert_eq!(
        (&message["webhookId"], &message["webhookName"]),
        (&json!(hook.id), &json!("Deploys"))
    );
    assert_eq!(heard(&mut eve).await, [Value::Null; 0]);
}

#[tokio::test]
async fn everyone_is_never_alerted_and_roles_only_if_anybody_may_mention_them() {
    let place = Place::new(Permissions::MANAGE_WEBHOOKS | Permissions::MENTION_EVERYONE).await;
    let hook = issue(&place).await;
    let on_call = place.add_role(2, Permissions::empty()).await;
    place
        .sql(format!(
            "UPDATE roles SET mentionable = 1 WHERE id = {on_call}"
        ))
        .await;
    let content = format!(
        "@everyone @here <@&{}> <@&{on_call}> <@&{}> <@&owner>",
        place.role, place.id
    );

    let body =
        json!({ "content": content, "allowed_mentions": { "parse": ["everyone", "roles"] } });
    let message = posted(&place, &hook.url, body).await;

    assert_eq!(message["content"], content);
    assert_eq!(message["mentionEveryone"], false);
    assert_eq!(message["mentionRoleIds"], json!([on_call]));
}

#[tokio::test]
async fn a_message_keeps_whom_it_was_from_after_changes_and_the_end_of_the_webhook() {
    let place = place().await;
    let hook = issue(&place).await;
    let named =
        json!({ "content": "one", "username": "CI", "avatar_url": "https://example.com/a.png" });
    let one = posted(&place, &hook.url, named).await;
    place
        .moderator
        .patch(&hook.item, &json!({ "name": "Renamed" }))
        .await
        .ok();
    let two = posted(&place, &hook.url, json!({ "embeds": [{ "title": "Two" }] })).await;
    let deleted = place.moderator.delete(&hook.item).await.ok();
    assert_eq!(deleted, json!({ "success": true }));
    let gone = post(&place, &hook.url, json!({ "content": "x" })).await;
    assert_eq!(gone.refusal(), (404, "not_found".into()));

    let reply = json!({ "content": "ok", "replyToId": two["id"] });
    let messages = format!("/api/channels/{}/messages", place.text);
    let reply = place.bob.post(&messages, &reply).await.ok();
    assert_eq!(reply["replyTo"]["user"]["displayName"], "Renamed");
    assert_eq!(reply["replyTo"]["embeds"][0]["title"], "Two");

    let history = place.bob.get(&messages).await.ok();
    assert_eq!((&history[0], &history[1]), (&one, &two));
    assert_eq!(
        (
            &one["user"]["displayName"],
            &one["user"]["avatar"],
            &one["webhookName"]
        ),
        (
            &json!("CI"),
            &json!("https://example.com/a.png"),
            &json!("Deploys")
        )
    );
    let card = &two["embeds"][0];
    assert_eq!(
        (&card["id"], &card["messageId"], &card["embedType"]),
        (
            &json!(format!("{}-0", id_of(&two))),
            &two["id"],
            &json!("webhook")
        )
    );
}

#[tokio::test]
async fn a_message_can_be_found_counted_pinned_and_deleted_and_nobody_edits_it() {
    let place = place().await;
    let hook = issue(&place).await;
    let id = id_of(&posted(&place, &hook.url, json!({ "content": "hello" })).await);
    let message = format!("/api/messages/{id}");

    let search = format!("/api/channels/{}/search?q=hello", place.text);
    let found = place.bob.get(&search).await.ok();
    assert_eq!(found["results"][0]["id"], id.as_str());
    let edited = place.bob.patch(&message, &json!({ "content": "x" })).await;
    assert_eq!(edited.refusal(), (403, "message_edit_not_author".into()));
    let deleted = place.bob.delete(&message).await;
    assert_eq!(deleted.status, 403);

    let pins = format!("/api/channels/{}/pins", place.text);
    let pinned = place.owner.post(&pins, &json!({ "messageId": id })).await;
    assert_eq!(pinned.status, 201);
    place.owner.delete(&message).await.ok();
    let left = place.number("SELECT count(*) FROM webhook_messages".to_owned());
    assert_eq!(left.await, 0);
}

#[tokio::test]
async fn a_webhook_writes_ten_messages_at_once() {
    let place = place().await;
    let (first, second) = (issue(&place).await, issue(&place).await);
    for _ in 0..10 {
        let answer = post(&place, &first.url, json!({ "content": "x" })).await;
        assert_eq!(answer.status, 204);
    }

    let limited = post(&place, &first.url, json!({ "content": "x" })).await;

    assert_eq!(limited.refusal(), (429, "rate_limited".into()));
    assert!(limited.headers.contains("retry-after: 2"));
    let other = post(&place, &second.url, json!({ "content": "x" })).await;
    assert_eq!(other.status, 204);
}

#[tokio::test]
async fn whoever_waits_gets_the_message_as_discord_would_write_it() {
    let place = place().await;
    let hook = issue(&place).await;
    let body = json!({ "content": "hi", "username": "CI", "embeds": [{
        "title": "T", "color": 255, "author": { "name": "a" }, "footer": { "text": "f" },
        "image": { "url": "https://example.com/i.png" }, "fields": [{ "name": "n", "value": "v" }] }] });

    let answer = post(&place, &format!("{}?wait=true", hook.url), body).await;

    assert_eq!(answer.status, 200);
    let message = answer.json();
    let id = id_of(&newest(&place, &place.owner).await);
    let written = message["timestamp"].as_str().unwrap();
    assert!(written.len() == 24 && written.ends_with('Z'));
    assert_eq!(
        message,
        json!({
            "id": id, "type": 0, "channel_id": place.text, "webhook_id": hook.id,
            "author": { "id": hook.id, "username": "CI", "avatar": null, "discriminator": "0000", "bot": true },
            "content": "hi", "timestamp": written, "edited_timestamp": null, "tts": false, "pinned": false,
            "mention_everyone": false, "mentions": [], "mention_roles": [], "attachments": [],
            "embeds": [{ "type": "rich", "title": "T", "color": 255,
                "fields": [{ "name": "n", "value": "v", "inline": false }],
                "author": { "name": "a" }, "footer": { "text": "f" }, "image": { "url": "https://example.com/i.png" } }],
        })
    );
}

/// Posts a body of this kind.
async fn post_raw(place: &Place, url: &str, kind: &str, body: &str) -> Answer {
    let request = format!(
        "POST {url} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\nContent-Type: {kind}\r\nContent-Length: {}\r\n\r\n{body}",
        body.len()
    );
    exchange(place.server.address, request.as_bytes()).await
}

#[tokio::test]
async fn slack_sends_json_or_a_form_and_nobody_else_sends_forms() {
    const FORM: &str = "application/x-www-form-urlencoded";
    const BODY: &str = "payload=%7B%22text%22%3A%22form%22%7D";
    let place = place().await;
    let hook = issue(&place).await;
    let slack = format!("{}/slack", hook.url);

    let json = post(&place, &slack, json!({ "text": "*up*" })).await;
    assert_eq!((json.status, json.text.as_str()), (200, "ok"));
    assert_eq!(newest(&place, &place.bob).await["content"], "**up**");

    let form = post_raw(&place, &slack, FORM, BODY).await;
    assert_eq!(form.status, 200);
    assert_eq!(newest(&place, &place.bob).await["content"], "form");
    let elsewhere = post_raw(&place, &hook.url, FORM, BODY).await;
    assert_eq!(elsewhere.refusal(), (415, "invalid_body".into()));
    let broken = post_raw(&place, &slack, FORM, "payload=x").await;
    assert_eq!(broken.refusal(), (400, "invalid_body".into()));
}

#[rstest]
#[case::nothing("{}", 400, "message_empty")]
#[case::no_json("{", 400, "invalid_body")]
#[case::no_object("[]", 400, "invalid_body")]
#[case::too_much(&format!("{{\"content\":\"{}\"}}", "x".repeat(4001)), 400, "content_too_long")]
#[case::far_too_much(&"x".repeat(129 * 1024), 413, "invalid_body")]
#[tokio::test]
async fn a_wrong_body_is_refused(#[case] body: &str, #[case] status: u16, #[case] code: &str) {
    let place = place().await;
    let hook = issue(&place).await;

    let answer = post_raw(&place, &hook.url, "application/json; charset=utf-8", body).await;

    assert_eq!(answer.refusal(), (status, code.to_owned()));
    let written = place.number("SELECT count(*) FROM webhook_messages".to_owned());
    assert_eq!(written.await, 0);
}

#[tokio::test]
async fn cards_the_old_server_stored_are_still_shown() {
    let place = place().await;
    let hook = issue(&place).await;
    let id = id_of(&posted(&place, &hook.url, json!({ "content": "x" })).await);
    let card = json!([{ "embedType": "webhook", "provider": null, "embedUrl": null, "width": null, "height": null,
        "url": "", "title": "Old", "description": null, "image": null, "color": null, "footer": "end",
        "id": format!("{id}-0"), "messageId": id, "dmMessageId": null, "createdAt": 1 }]);
    place
        .sql(format!("UPDATE webhook_messages SET embeds = '{card}'"))
        .await;

    let message = newest(&place, &place.bob).await;

    assert_eq!(message["embeds"], card);
}
