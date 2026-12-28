//! Playing: rooms, who gets in, and what games can ask for.

use serde_json::{Value, json};

use super::{Table, show};
use crate::common::{Answer, Person};

#[tokio::test]
async fn somebody_opens_a_room_and_the_others_see_it_and_play() {
    let mut table = Table::new().await;
    let (alice, bob) = (table.scene.alice.clone(), table.scene.bob.clone());

    let answer = table.open(&alice).await;

    assert_eq!(answer.status, 201);
    assert!(answer.headers.contains("cache-control: no-store"));
    assert_eq!(
        answer.ok(),
        json!({ "roomId": "r1", "version": "1.0.0", "features": {}, "result": { "hello": "you" } })
    );
    assert_eq!(
        table.rooms().await,
        json!([{ "roomId": "r1", "phase": "lobby", "playerCount": 1, "features": {} }])
    );

    let path = format!("{}?since=4&twice=1&twice=2", table.room_path());
    let seen = bob.get(&path).await;
    assert!(seen.headers.contains("cache-control: no-store"));
    assert_eq!(
        seen.ok(),
        json!({
            "type": "call", "method": "getState",
            "args": ["r1", table.channel, bob.id, { "since": "4" }],
        })
    );
    let answer = json!({ "type": "return", "value": [1, "two"] });
    let done = table
        .act(&bob, &json!({ "act": "~a", "call": answer }))
        .await;
    assert_eq!(done.ok(), json!([1, "two"]));

    let call = json!([table.channel, "r1"]);
    table.ask("notifyChannel", call).await.ok();
    let told = table.alice.wait_for("game_updated").await;
    assert_eq!(
        told,
        json!({ "type": "game_updated", "channelId": table.channel, "gameId": "dice", "roomId": "r1" })
    );
}

#[tokio::test]
async fn everybody_sees_who_plays_what_until_the_room_is_over() {
    let mut table = Table::new().await;
    let alice = table.scene.alice.clone();
    table.open(&alice).await.ok();
    table.bob.drain().await;

    show(&mut table.alice, "r1").await;
    let shown = table.bob.wait_for("voice_status_update").await;
    assert_eq!(
        shown["game"],
        json!({ "gameId": "dice", "roomId": "r1", "name": "Dice" })
    );
    show(&mut table.alice, "r2").await;
    let wrong = table.bob.wait_for("voice_status_update").await;
    assert_eq!(wrong["game"], Value::Null);
    show(&mut table.alice, "r1").await;
    table.bob.wait_for("voice_status_update").await;

    table.act(&alice, &json!({ "act": "~e" })).await.ok();
    table.server.app.tick_games().await;

    let over = table.bob.wait_for("voice_status_update").await;
    assert_eq!(over["userId"], json!(alice.id));
    assert_eq!(over["game"], Value::Null);
    assert_eq!(table.rooms().await, json!([]));
    let gone = alice.get(&table.room_path()).await;
    assert_eq!(gone.refusal(), (404, "game_room_not_found".to_owned()));
}

#[tokio::test]
async fn only_people_in_the_call_play() {
    let mut table = Table::new().await;
    let bob = table.scene.bob.clone();
    table.open(&bob).await.ok();
    let carol = table.server.person("carol").await;
    let channels = bob.get(&format!("/api/spaces/{}", table.space)).await.ok()["channels"].clone();
    let text = channels
        .as_array()
        .unwrap()
        .iter()
        .find(|channel| channel["type"] == "text")
        .unwrap()["id"]
        .as_str()
        .unwrap();

    table.bob.send(&json!({ "type": "voice_leave" })).await;
    table.bob.wait_for("voice_state_update").await;

    let everything = async |person: &Person, channel: &str| -> Vec<Answer> {
        let games = format!("/api/channels/{channel}/games");
        let rooms = format!("{games}/dice/rooms");
        vec![
            person.get(&games).await,
            person.post(&rooms, &json!({})).await,
            person.get(&format!("{rooms}/r1")).await,
            person.post(&format!("{rooms}/r1"), &json!({})).await,
        ]
    };
    for answer in everything(&bob, &table.channel).await {
        assert_eq!(answer.refusal(), (403, "game_voice_required".to_owned()));
    }
    for (person, channel) in [
        (&carol, table.channel.as_str()),
        (&table.scene.alice, text),
        (&table.scene.alice, "123"),
        (&table.scene.alice, "abc"),
    ] {
        for answer in everything(person, channel).await {
            assert_eq!(answer.refusal(), (404, "channel_not_found".to_owned()));
        }
    }
}

#[tokio::test]
async fn a_room_and_a_game_that_are_not_there_are_not_found() {
    let table = Table::new().await;
    let alice = &table.scene.alice;
    let games = format!("/api/channels/{}/games", table.channel);

    for (path, code) in [
        ("chess/rooms", "game_not_found"),
        ("Dice!/rooms", "game_not_found"),
        ("dice/rooms/r1", "game_room_not_found"),
        ("chess/rooms/r1", "game_room_not_found"),
    ] {
        let answer = alice.post(&format!("{games}/{path}"), &json!({})).await;
        assert_eq!(answer.refusal(), (404, code.to_owned()), "{path}");
    }
}

#[tokio::test]
async fn what_a_game_throws_is_a_refusal_if_it_has_a_code() {
    let table = Table::new().await;
    let alice = &table.scene.alice;
    table.open(alice).await.ok();

    for (name, message, expected) in [
        ("Error", "juno_full", (400, "juno_full")),
        ("Error", "forbidden", (403, "forbidden")),
        // The client would sign out.
        ("Error", "unauthorized", (500, "internal_error")),
        ("TypeError", "x is undefined", (500, "internal_error")),
        ("GameProgressionError", "Invalid xp", (400, "invalid_body")),
    ] {
        let throw = json!({ "type": "throw", "name": name, "message": message });
        let answer = table
            .act(alice, &json!({ "act": "~a", "call": throw }))
            .await;
        assert_eq!(answer.refusal(), (expected.0, expected.1.to_owned()));
        assert!(!answer.text.contains("undefined"));
    }
}

#[tokio::test]
async fn a_message_to_a_game_has_a_limited_size() {
    let table = Table::new().await;
    let alice = &table.scene.alice;
    table.open(alice).await.ok();

    let fits = json!({ "text": "x".repeat(8000) });
    let long = json!({ "text": "x".repeat(8192) });

    assert_eq!(table.act(alice, &fits).await.status, 200);
    let refused = table.act(alice, &long).await;
    assert_eq!(refused.refusal(), (400, "validation_failed".to_owned()));
    let refused = alice.post(&table.rooms_path(), &long).await;
    assert_eq!(refused.refusal(), (400, "validation_failed".to_owned()));
}

#[tokio::test]
async fn somebody_opens_only_a_few_rooms_a_minute() {
    let table = Table::new().await;
    for _ in 0..5 {
        table.open(&table.scene.alice).await.ok();
    }

    let refused = table.open(&table.scene.alice).await;

    assert_eq!(refused.refusal(), (429, "rate_limited".to_owned()));
    assert!(refused.headers.contains("retry-after: "));
    table.open(&table.scene.bob).await.ok();
}

#[tokio::test]
async fn a_game_knows_the_call_and_the_people_in_it() {
    let mut table = Table::new().await;
    let (alice, bob) = (table.scene.alice.clone(), table.scene.bob.clone());
    table.open(&alice).await.ok();
    table
        .scene
        .change(&format!(
            "UPDATE users SET display_name = 'Bobby', avatar = 'b.webp', avatar_color = '#123456' WHERE id = {bob};
             UPDATE space_members SET nickname = 'Bee' WHERE user_id = {bob};",
            bob = bob.id
        ))
        .await;
    let (channel, space) = (table.channel.clone(), table.space.clone());

    let space_of = table.ask("getChannelSpaceId", json!([channel])).await;
    assert_eq!(space_of.ok(), json!(space));
    let unknown = table.ask("getChannelSpaceId", json!(["12"])).await;
    assert_eq!(unknown.ok(), Value::Null);
    let there = table.ask("isUserInVoice", json!([channel, alice.id])).await;
    assert_eq!(there.ok(), json!(true));
    let elsewhere = table.ask("isUserInVoice", json!(["12", alice.id])).await;
    assert_eq!(elsewhere.ok(), json!(false));

    let people = json!([space, [bob.id, alice.id, "12", "x"]]);
    let people = table.ask("getProfiles", people).await.ok();
    assert_eq!(people.as_object().unwrap().len(), 2);
    assert_eq!(
        people[&bob.id],
        json!({
            "userId": bob.id, "username": "bob", "displayName": "Bobby", "nickname": "Bee",
            "avatarUrl": "/api/uploads/b.webp", "avatarColor": "#123456",
        })
    );
    assert_eq!(people[&alice.id]["displayName"], "alice");
    assert_eq!(people[&alice.id]["avatarUrl"], Value::Null);

    table.alice.send(&json!({ "type": "voice_leave" })).await;
    table.alice.wait_for("voice_state_update").await;
    let left = table.ask("isUserInVoice", json!([channel, alice.id])).await;
    assert_eq!(left.ok(), json!(false));
    for method in ["log.info", "log.warn", "log.error"] {
        table.ask(method, json!(["hello", { "a": 1 }])).await.ok();
    }
}

#[tokio::test]
async fn a_game_gets_only_what_its_manifest_asks_for() {
    let table = Table::with(&json!({ "permissions": [] }), |_| {}).await;
    table.open(&table.scene.alice).await.ok();

    for (method, permission) in [
        ("isUserInVoice", "voice.presence"),
        ("getProfiles", "profiles.read"),
        ("progression.readRanking", "ranking.read"),
        ("progression.settleRound", "ranking.write"),
        ("readFile", ""),
    ] {
        let refused = table.ask(method, json!(["1", "2"])).await;
        assert_eq!(refused.status, 500, "{method} {permission}");
    }
    let allowed = table.ask("getChannelSpaceId", json!([table.channel])).await;
    assert_eq!(allowed.ok(), json!(table.space));
}
