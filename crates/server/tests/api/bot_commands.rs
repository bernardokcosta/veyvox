//! What a bot says its commands are, and who is offered them.

use rstest::rstest;
use serde_json::{Value, json};
use veyvox_domain::permissions::Permissions;

use crate::{
    bots::{add, bot},
    common::Person,
    place::Place,
};

pub const COMMANDS: &str = "/api/bots/@me/commands";

/// Replaces the commands of a bot.
pub async fn register(bot: &Person, commands: Value) -> Value {
    let request = json!({ "commands": commands });
    bot.put(COMMANDS, &request).await.ok()["commands"].clone()
}

/// A bot of Alice in her space, which may see and write.
pub async fn radio(place: &Place, commands: Value) -> Person {
    let radio = bot(&place.owner, "radio").await;
    add(place, &place.owner, &radio, None).await.ok();
    register(&radio, commands).await;
    radio
}

/// The commands somebody is offered in a channel or a direct conversation, with their steps.
async fn offered(person: &Person, chat: &str) -> Value {
    person.get(&format!("/api/commands?{chat}")).await.ok()["commands"].clone()
}

fn names(commands: &Value) -> Vec<&str> {
    let commands = commands.as_array().unwrap();
    commands
        .iter()
        .map(|command| command["name"].as_str().unwrap())
        .collect()
}

#[tokio::test]
async fn a_bot_replaces_all_its_commands_and_those_that_stay_keep_their_id() {
    let place = Place::new(Permissions::empty()).await;
    let radio = bot(&place.bob, "radio").await;

    let first = register(
        &radio,
        json!([{ "name": "stop", "description": " Stops ", "requiredPermissions": ["KICK_MEMBERS"] },
               { "name": "play", "description": "Plays", "options": [
                   { "name": "query", "description": "What", "type": "string", "required": true }] }]),
    )
    .await;
    assert_eq!(names(&first), ["play", "stop"]);
    assert_eq!(first[0]["botId"], radio.id.as_str());
    assert_eq!(
        first[0]["options"],
        json!([{ "name": "query", "description": "What", "type": "string", "required": true }])
    );
    assert!(first[0].get("requiredPermissions").is_none() && first[0]["updatedAt"].is_i64());
    assert_eq!(first[1]["description"], "Stops");
    assert_eq!(
        first[1]["requiredPermissions"],
        json!(Permissions::KICK_MEMBERS)
    );

    let second = register(
        &radio,
        json!([{ "name": "stop", "description": "Halts" }, { "name": "again", "description": "Again" }]),
    )
    .await;
    assert_eq!(names(&second), ["again", "stop"]);
    assert_eq!(second[1]["id"], first[1]["id"]);
    assert!(second[1].get("requiredPermissions").is_none());
    assert_eq!(radio.get(COMMANDS).await.ok()["commands"], second);
}

#[tokio::test]
async fn a_wrong_command_is_refused_with_where_it_is_and_nothing_changes() {
    let place = Place::new(Permissions::empty()).await;
    let radio = bot(&place.bob, "radio").await;
    let before = register(&radio, json!([{ "name": "play", "description": "Plays" }])).await;

    let request = json!({ "commands": [{ "name": "stop", "description": "Stops", "options": [
        { "name": "Now", "description": "x", "type": "boolean" }] }] });
    let answer = radio.put(COMMANDS, &request).await;

    assert_eq!(answer.refusal(), (400, "validation_failed".into()));
    let details = &answer.json()["details"];
    assert_eq!(details["field"], "commands[0].options[0].name");
    assert_eq!(
        details["reason"],
        "must be 1 to 32 characters of a-z, 0-9, _ and -"
    );
    assert_eq!(radio.get(COMMANDS).await.ok()["commands"], before);
    assert_eq!(
        radio.put(COMMANDS, &json!({})).await.refusal(),
        (400, "validation_failed".into())
    );
}

#[tokio::test]
async fn people_have_no_commands() {
    let place = Place::new(Permissions::empty()).await;

    let (read, written) = (
        place.bob.get(COMMANDS).await,
        place.bob.put(COMMANDS, &json!({ "commands": [] })).await,
    );

    assert_eq!(read.refusal(), (403, "bot_account_required".into()));
    assert_eq!(written.refusal(), (403, "bot_account_required".into()));
}

#[tokio::test]
async fn commands_can_be_replaced_ten_times_in_five_minutes() {
    let place = Place::new(Permissions::empty()).await;
    let radio = bot(&place.bob, "radio").await;
    for _ in 0..10 {
        register(&radio, json!([])).await;
    }

    let answer = radio.put(COMMANDS, &json!({ "commands": [] })).await;

    assert_eq!(answer.refusal(), (429, "rate_limited".into()));
}

#[tokio::test]
async fn a_chat_offers_the_commands_of_its_bots_with_whose_they_are() {
    let place = Place::new(Permissions::empty()).await;
    let radio = radio(&place, json!([{ "name": "play", "description": "Plays" }])).await;
    let elsewhere = bot(&place.owner, "elsewhere").await;
    register(&elsewhere, json!([{ "name": "x", "description": "x" }])).await;
    let dm = place.dm(&[&place.bob, &elsewhere]).await;

    let in_channel = offered(&place.bob, &format!("channelId={}", place.text)).await;
    let in_dm = offered(&place.bob, &format!("dmChannelId={dm}")).await;

    assert_eq!(names(&in_channel), ["play"]);
    let of = &in_channel[0]["bot"];
    assert_eq!(
        (&of["id"], &of["username"]),
        (&json!(radio.id), &json!("radio"))
    );
    assert!(of["avatarColor"].is_string() && of["avatar"].is_null());
    assert_eq!(names(&in_dm), ["x"]);
}

#[tokio::test]
async fn commands_and_steps_somebody_may_not_give_are_not_offered() {
    let place = Place::new(Permissions::KICK_MEMBERS).await;
    let commands = json!([
        { "name": "kick", "description": "x", "requiredPermissions": ["KICK_MEMBERS"] },
        { "name": "music", "description": "x", "options": [
            { "name": "play", "description": "x", "type": "subcommand" },
            { "name": "queue", "description": "x", "type": "subcommand_group", "options": [
                { "name": "clear", "description": "x", "type": "subcommand", "requiredPermissions": ["KICK_MEMBERS"] }] }] },
    ]);
    let radio = radio(&place, commands).await;
    let dm = place.dm(&[&place.moderator, &radio]).await;
    let channel = format!("channelId={}", place.text);
    let steps = |commands: &Value| {
        names(&commands[commands.as_array().unwrap().len() - 1]["options"]).join(" ")
    };

    let to_bob = offered(&place.bob, &channel).await;
    let to_moderator = offered(&place.moderator, &channel).await;
    let in_dm = offered(&place.moderator, &format!("dmChannelId={dm}")).await;

    assert_eq!(
        (names(&to_bob), steps(&to_bob)),
        (vec!["music"], "play".to_owned())
    );
    assert_eq!(names(&to_moderator), ["kick", "music"]);
    assert_eq!(steps(&to_moderator), "play queue");
    assert_eq!(
        (names(&in_dm), steps(&in_dm)),
        (vec!["music"], "play".to_owned())
    );
}

#[rstest]
#[case::neither("")]
#[case::both("channelId=1&dmChannelId=1")]
#[tokio::test]
async fn a_chat_is_named_in_one_way(#[case] chat: &str) {
    let place = Place::new(Permissions::empty()).await;

    let answer = place.bob.get(&format!("/api/commands?{chat}")).await;

    assert_eq!(answer.refusal(), (400, "validation_failed".into()));
    assert_eq!(answer.json()["details"]["field"], "channelId");
}

#[tokio::test]
async fn commands_are_only_offered_to_whoever_sees_the_chat() {
    let place = Place::new(Permissions::empty()).await;
    radio(&place, json!([{ "name": "play", "description": "x" }])).await;
    place.hide(&place.text).await;
    let dm = place.dm(&[&place.owner, &place.moderator]).await;
    let ask =
        async |person: &Person, chat: String| person.get(&format!("/api/commands?{chat}")).await;

    let hidden = ask(&place.bob, format!("channelId={}", place.text)).await;
    let not_there = ask(&place.admin, format!("channelId={}", place.text)).await;
    let foreign = ask(&place.bob, format!("dmChannelId={dm}")).await;
    let missing = ask(&place.bob, "channelId=1".to_owned()).await;

    assert_eq!(hidden.refusal(), (403, "missing_permission".into()));
    assert_eq!(not_there.refusal(), (403, "missing_permission".into()));
    assert_eq!(foreign.refusal(), (403, "not_dm_member".into()));
    assert_eq!(missing.refusal(), (404, "channel_not_found".into()));
}
