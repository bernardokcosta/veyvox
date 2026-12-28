//! Giving commands to bots, and their answers.

use rstest::rstest;
use serde_json::{Value, json};
use veyvox_domain::permissions::Permissions;

use crate::{
    bot_commands::radio,
    bots::{add, bot},
    common::{Answer, Person, Socket},
    place::{Place, heard, id_of, types},
};

/// The commands of the bot most of these tests are about.
fn commands() -> Value {
    json!([
        { "name": "play", "description": "x", "options": [
            { "name": "query", "description": "x", "type": "string", "required": true },
            { "name": "volume", "description": "x", "type": "integer", "minValue": 1, "maxValue": 5 },
            { "name": "for", "description": "x", "type": "user" },
            { "name": "in", "description": "x", "type": "channel", "channelTypes": ["voice"] },
            { "name": "as", "description": "x", "type": "role" }] },
        { "name": "queue", "description": "x", "options": [
            { "name": "clear", "description": "x", "type": "subcommand", "requiredPermissions": ["KICK_MEMBERS"] }] },
    ])
}

async fn invoke(person: &Person, bot: &Person, request: Value) -> Answer {
    let mut request = request;
    request["botId"] = json!(bot.id);
    person.post("/api/interactions", &request).await
}

/// Bob asks the bot to play something, and gets the id of that.
async fn play(place: &Place, radio: &Person) -> String {
    let request =
        json!({ "command": "play", "channelId": place.text, "options": { "query": "jazz" } });
    id_of(&invoke(&place.bob, radio, request).await.ok())
}

async fn respond(bot: &Person, id: &str, response: Value) -> Answer {
    bot.post(&format!("/api/interactions/{id}/respond"), &response)
        .await
}

/// A place with a connected bot.
async fn with_radio(permissions: Permissions) -> (Place, Person, Socket) {
    let place = Place::new(permissions).await;
    let radio = radio(&place, commands()).await;
    let mut socket = radio.connect().await;
    heard(&mut socket).await;
    (place, radio, socket)
}

#[tokio::test]
async fn a_command_goes_to_its_bot_with_what_its_ids_name() {
    let (place, radio, mut bot_socket) = with_radio(Permissions::empty()).await;
    let mut bob = place.bob.connect().await;

    let answer = invoke(
        &place.bob,
        &radio,
        json!({ "command": "play", "channelId": place.text, "options": {
            "query": "jazz", "volume": 3.0, "for": place.moderator.id, "in": place.voice, "as": place.role } }),
    )
    .await;

    assert_eq!(answer.status, 201);
    let invoked = answer.json();
    assert!(invoked["expiresAt"].is_i64());
    let event = bot_socket.wait_for("interaction_created").await;
    let interaction = &event["interaction"];
    assert_eq!(interaction["id"], invoked["id"]);
    assert_eq!(interaction["expiresAt"], invoked["expiresAt"]);
    assert_eq!(
        (&interaction["command"], &interaction["user"]["id"]),
        (&json!("play"), &json!(place.bob.id))
    );
    assert_eq!(
        (&interaction["channelId"], &interaction["spaceId"]),
        (&json!(place.text), &json!(place.id))
    );
    assert!(interaction.get("subcommand").is_none() && interaction.get("dmChannelId").is_none());
    assert_eq!(
        interaction["options"],
        json!({ "query": "jazz", "volume": 3, "for": place.moderator.id, "in": place.voice, "as": place.role })
    );
    let resolved = &interaction["resolved"];
    assert_eq!(
        resolved["users"][&place.moderator.id]["username"],
        "mallory"
    );
    assert_eq!(resolved["channels"][&place.voice]["type"], "voice");
    let role = &resolved["roles"][&place.role];
    assert!(role["name"] == "role" && role.get("permissions").is_none());
    assert!(!types(&heard(&mut bob).await).contains(&"interaction_created"));
}

#[tokio::test]
async fn a_step_of_a_command_can_ask_for_more_than_the_command() {
    let (place, radio, mut socket) = with_radio(Permissions::KICK_MEMBERS).await;
    let request = json!({ "command": "queue", "channelId": place.text, "subcommand": ["clear"] });

    let refused = invoke(&place.bob, &radio, request.clone()).await;
    assert_eq!(refused.refusal(), (403, "missing_permission".into()));
    assert_eq!(refused.json()["details"]["permission"], "KICK_MEMBERS");

    invoke(&place.moderator, &radio, request).await.ok();
    let event = socket.wait_for("interaction_created").await;
    assert_eq!(event["interaction"]["subcommand"], json!(["clear"]));
    assert!(event["interaction"].get("resolved").is_none());
}

#[rstest]
#[case::no_command(json!({ "command": "" }), "command", "is required")]
#[case::no_path(json!({ "command": "queue" }), "subcommand", "is required: one of clear")]
#[case::a_missing_value(json!({ "command": "play" }), "options.query", "is required")]
#[case::a_hidden_channel(json!({ "command": "play", "options": { "query": "x", "in": "hidden" } }), "options.in", "must be a channel of this space")]
#[case::another_kind(json!({ "command": "play", "options": { "query": "x", "in": "text" } }), "options.in", "must be a channel of type voice")]
#[case::somebody_else(json!({ "command": "play", "options": { "query": "x", "for": "admin" } }), "options.for", "must be a member of this chat")]
#[case::no_role(json!({ "command": "play", "options": { "query": "x", "as": "1" } }), "options.as", "must be a role of this space")]
#[tokio::test]
async fn what_does_not_fit_a_command_never_reaches_the_bot(
    #[case] request: Value,
    #[case] field: &str,
    #[case] reason: &str,
) {
    let (place, radio, mut socket) = with_radio(Permissions::empty()).await;
    place.hide(&place.voice).await;
    let mut request = request;
    request["channelId"] = json!(place.text);
    for (name, stand_in, id) in [
        ("in", "hidden", &place.voice),
        ("in", "text", &place.text),
        ("for", "admin", &place.admin.id),
    ] {
        if request["options"][name] == stand_in {
            request["options"][name] = json!(id);
        }
    }
    heard(&mut socket).await;

    let answer = invoke(&place.bob, &radio, request).await;

    assert_eq!(answer.refusal(), (400, "validation_failed".into()));
    let details = &answer.json()["details"];
    assert_eq!(
        (&details["field"], &details["reason"]),
        (&json!(field), &json!(reason))
    );
    assert_eq!(heard(&mut socket).await, [Value::Null; 0]);
}

#[tokio::test]
async fn a_command_needs_a_bot_that_is_there_and_somebody_who_may_write() {
    let (place, radio, mut socket) = with_radio(Permissions::empty()).await;
    let elsewhere = bot(&place.owner, "elsewhere").await;
    let request =
        json!({ "command": "play", "channelId": place.text, "options": { "query": "x" } });

    let of_a_bot = invoke(&radio, &radio, request.clone()).await;
    let of_nobody = invoke(&place.bob, &elsewhere, request.clone()).await;
    let of_a_person = invoke(&place.bob, &place.owner, request.clone()).await;
    let unknown = json!({ "command": "stop", "channelId": place.text });
    let unknown = invoke(&place.bob, &radio, unknown).await;
    let not_there = invoke(&place.admin, &radio, request.clone()).await;
    let no_id = place.bob.post("/api/interactions", &request).await;

    assert_eq!(
        of_a_bot.refusal(),
        (403, "bots_cannot_invoke_commands".into())
    );
    assert_eq!(of_nobody.refusal(), (404, "bot_not_found".into()));
    assert_eq!(of_a_person.refusal(), (404, "bot_not_found".into()));
    assert_eq!(unknown.refusal(), (404, "command_not_found".into()));
    assert_eq!(not_there.refusal(), (403, "missing_permission".into()));
    assert_eq!(no_id.json()["details"]["field"], "botId");

    let silent = place
        .set(
            &place.owner,
            &place.text,
            "role",
            &place.id,
            Permissions::empty(),
            Permissions::SEND_MESSAGES,
        )
        .await;
    silent.ok();
    let muted = invoke(&place.bob, &radio, request).await;
    assert_eq!(muted.refusal(), (403, "missing_permission".into()));
    assert_eq!(muted.json()["details"]["permission"], "SEND_MESSAGES");
    assert!(!types(&heard(&mut socket).await).contains(&"interaction_created"));
}

#[tokio::test]
async fn a_bot_that_is_not_connected_is_unavailable() {
    let place = Place::new(Permissions::empty()).await;
    let radio = radio(&place, commands()).await;

    let request =
        json!({ "command": "play", "channelId": place.text, "options": { "query": "x" } });
    let answer = invoke(&place.bob, &radio, request).await;

    assert_eq!(answer.refusal(), (409, "bot_unavailable".into()));
    let stored = place.number("SELECT count(*) FROM interactions".to_owned());
    assert_eq!(stored.await, 0);
}

#[tokio::test]
async fn an_answer_is_a_message_of_the_bot_and_there_are_five() {
    let (place, radio, _socket) = with_radio(Permissions::empty()).await;
    let id = play(&place, &radio).await;

    // One that is refused does not count.
    let empty = respond(&radio, &id, json!({ "content": " " })).await;
    assert_eq!(empty.refusal(), (400, "message_empty".into()));
    for _ in 0..5 {
        let answer = respond(&radio, &id, json!({ "content": "Playing" })).await;
        assert_eq!(answer.status, 201);
        let message = answer.json();
        assert_eq!(
            (
                &message["content"],
                &message["userId"],
                &message["channelId"]
            ),
            (&json!("Playing"), &json!(radio.id), &json!(place.text))
        );
    }
    let sixth = respond(&radio, &id, json!({ "content": "Playing" })).await;

    assert_eq!(
        sixth.refusal(),
        (429, "interaction_responses_exceeded".into())
    );
}

#[tokio::test]
async fn an_ephemeral_answer_is_only_told_to_whoever_asked_and_not_stored() {
    let (place, radio, _socket) = with_radio(Permissions::empty()).await;
    let id = play(&place, &radio).await;
    let (mut bob, mut owner) = (place.bob.connect().await, place.owner.connect().await);
    let before = place
        .number("SELECT count(*) FROM messages".to_owned())
        .await;

    let answer = respond(&radio, &id, json!({ "content": "Psst", "ephemeral": true })).await;

    assert_eq!(answer.status, 201);
    let reply = answer.json();
    assert_eq!(
        (
            &reply["interactionId"],
            &reply["command"],
            &reply["content"]
        ),
        (&json!(id), &json!("play"), &json!("Psst"))
    );
    assert_eq!(
        (&reply["user"]["id"], &reply["channelId"], &reply["spaceId"]),
        (&json!(radio.id), &json!(place.text), &json!(place.id))
    );
    assert_eq!(bob.wait_for("interaction_ephemeral").await["reply"], reply);
    assert_eq!(heard(&mut owner).await, [Value::Null; 0]);
    let after = place
        .number("SELECT count(*) FROM messages".to_owned())
        .await;
    assert_eq!(after, before);
}

#[rstest]
#[case::nothing(json!({ "ephemeral": true }), "message_empty")]
#[case::too_long(json!({ "ephemeral": true, "content": "x".repeat(4001) }), "content_too_long")]
#[case::files(json!({ "ephemeral": true, "content": "x", "attachments": ["a"] }), "validation_failed")]
#[case::no_flag(json!({ "ephemeral": 1, "content": "x" }), "validation_failed")]
#[tokio::test]
async fn a_wrong_ephemeral_answer_is_refused(#[case] response: Value, #[case] code: &str) {
    let (place, radio, _socket) = with_radio(Permissions::empty()).await;
    let id = play(&place, &radio).await;

    let answer = respond(&radio, &id, response).await;

    assert_eq!(answer.refusal().1, code);
    let counted = place.number("SELECT responses FROM interactions".to_owned());
    assert_eq!(counted.await, 0);
}

#[tokio::test]
async fn only_the_bot_that_was_asked_can_answer_and_only_for_a_while() {
    let (place, radio, _socket) = with_radio(Permissions::empty()).await;
    let other = bot(&place.owner, "other").await;
    add(&place, &place.owner, &other, None).await.ok();
    let id = play(&place, &radio).await;
    let response = json!({ "content": "x" });

    let by_bob = respond(&place.bob, &id, response.clone()).await;
    let by_other = respond(&other, &id, response.clone()).await;
    assert_eq!(by_bob.refusal(), (403, "bot_account_required".into()));
    assert_eq!(by_other.refusal(), (404, "interaction_not_found".into()));

    place
        .sql("UPDATE interactions SET expires_at = 1".to_owned())
        .await;
    let late = respond(&radio, &id, response).await;
    assert_eq!(late.refusal(), (410, "interaction_expired".into()));
}

#[tokio::test]
async fn an_answer_is_refused_where_the_bot_may_not_write_any_more() {
    let (place, radio, _socket) = with_radio(Permissions::empty()).await;
    let id = play(&place, &radio).await;
    let silent = Permissions::SEND_MESSAGES;
    place
        .set(
            &place.owner,
            &place.text,
            "member",
            &radio.id,
            Permissions::empty(),
            silent,
        )
        .await
        .ok();

    let answer = respond(&radio, &id, json!({ "content": "x" })).await;

    assert_eq!(answer.refusal(), (403, "missing_permission".into()));
    let counted = place.number("SELECT responses FROM interactions".to_owned());
    assert_eq!(counted.await, 0);
}

#[tokio::test]
async fn a_command_in_a_direct_conversation_is_answered_there() {
    let (place, radio, mut socket) = with_radio(Permissions::empty()).await;
    let dm = place.dm(&[&place.bob, &radio]).await;
    let request =
        |options: Value| json!({ "command": "play", "dmChannelId": dm, "options": options });

    let role = invoke(
        &place.bob,
        &radio,
        request(json!({ "query": "x", "as": place.role })),
    )
    .await;
    assert_eq!(
        role.json()["details"]["reason"],
        "a role can only be chosen in a space"
    );
    let id = id_of(
        &invoke(&place.bob, &radio, request(json!({ "query": "x" })))
            .await
            .ok(),
    );
    let event = socket.wait_for("interaction_created").await;
    let interaction = &event["interaction"];
    assert_eq!(interaction["dmChannelId"], dm.as_str());
    assert!(interaction.get("channelId").is_none() && interaction.get("spaceId").is_none());

    let message = respond(&radio, &id, json!({ "content": "Playing" }))
        .await
        .ok();
    assert_eq!(message["dmChannelId"], dm.as_str());
    let hint = json!({ "content": "Psst", "ephemeral": true });
    assert_eq!(
        respond(&radio, &id, hint).await.ok()["dmChannelId"],
        dm.as_str()
    );
}

#[tokio::test]
async fn commands_are_limited_and_what_is_long_over_is_forgotten() {
    let (place, radio, _socket) = with_radio(Permissions::empty()).await;
    play(&place, &radio).await;
    place
        .sql("UPDATE interactions SET expires_at = 1".to_owned())
        .await;

    play(&place, &radio).await;
    let stored = place.number("SELECT count(*) FROM interactions".to_owned());
    assert_eq!(stored.await, 1);

    let mut refused = None;
    for _ in 0..60 {
        let answer = invoke(&place.bob, &radio, json!({})).await;
        if answer.status == 429 {
            refused = Some(answer);
            break;
        }
    }
    assert_eq!(refused.unwrap().refusal(), (429, "rate_limited".into()));
}
