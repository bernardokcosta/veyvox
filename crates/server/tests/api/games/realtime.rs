//! Real-time games: who gets to `veyvox-play`, and what a game and its rules say to each
//! other. The program itself is this test.

use serde_json::{Value, json};
use tokio::sync::mpsc;
use veyvox_protocol::play::{FromPlay, ToPlay};
use veyvox_services::play::Program;

use super::{Table, fixture::files, install, installed, show, until};
use crate::common::{Answer, Person};

/// Changes to the manifest that make the game one with rules on the server.
fn with_rules() -> Value {
    json!({
        "permissions": ["realtime.data"],
        "entry": {
            "server": "server.wasm", "client": "web/index.html", "simulation": "rules.wasm",
            "icon": "web/icon.webp", "cover": "web/cover.webp",
        },
    })
}

fn run_program(table: &Table) -> mpsc::Receiver<ToPlay> {
    let (link, orders) = mpsc::channel(16);
    table.server.app.play_started(Program {
        orders: link,
        port: 7777,
        relay_port: 0,
        stun_port: Some(7778),
        certificate: "hash".to_owned(),
    });
    orders
}

fn told(orders: &mut mpsc::Receiver<ToPlay>) -> Vec<ToPlay> {
    std::iter::from_fn(|| orders.try_recv().ok()).collect()
}

async fn enter(table: &Table, person: &Person, room: &str) -> Answer {
    let path = format!("{}/{room}/realtime", table.rooms_path());
    person.post(&path, &json!({})).await
}

/// Everybody sees that Alice has a room open, or that she has none.
async fn alice_shows(table: &mut Table, room: &str) {
    show(&mut table.alice, room).await;
    table.bob.wait_for("voice_status_update").await;
}

/// Alice has a room open, and is let in.
async fn played(manifest: &Value) -> (Table, mpsc::Receiver<ToPlay>, u64) {
    let mut table = Table::with(manifest, |_| {}).await;
    let mut orders = run_program(&table);
    let alice = table.scene.alice.clone();
    table.open(&alice).await.ok();
    alice_shows(&mut table, "r1").await;

    enter(&table, &alice, "r1").await.ok();

    let ToPlay::Open { arena, .. } = told(&mut orders)[0] else {
        panic!("no arena was opened");
    };
    (table, orders, arena)
}

#[tokio::test]
async fn whoever_has_a_room_open_gets_to_its_players() {
    let mut table = Table::with(&json!({ "permissions": ["realtime.data"] }), |_| {}).await;
    let (alice, bob) = (table.scene.alice.clone(), table.scene.bob.clone());
    let mut orders = run_program(&table);
    let made = table.open(&alice).await.ok();
    assert_eq!(made["features"], json!({ "realtime": 1 }));

    // The room is there, but nobody shows that they have it open.
    let early = enter(&table, &alice, "r1").await;
    assert_eq!(early.refusal(), (404, "game_room_not_found".to_owned()));
    alice_shows(&mut table, "r1").await;
    let answer = enter(&table, &alice, "r1").await;

    assert!(answer.headers.contains("cache-control: no-store"));
    let admission = answer.ok();
    assert_eq!(admission["relay"], "/api/play");
    assert_eq!(admission["stun"], Value::Null);
    let told = told(&mut orders);
    assert!(matches!(
        &told[0],
        ToPlay::Open {
            simulation: None,
            ..
        }
    ));
    assert!(matches!(
        &told[1],
        ToPlay::Admit { ticket, player, .. }
            if admission["ticket"] == json!(ticket) && json!(player) == json!(alice.id)
    ));
    for (person, room) in [(&bob, "r1"), (&alice, "r2")] {
        let refused = enter(&table, person, room).await;
        assert_eq!(refused.refusal(), (404, "game_room_not_found".to_owned()));
    }
}

#[tokio::test]
async fn players_are_told_their_address_only_if_an_admin_allowed_direct_connections() {
    let manifest = json!({
        "permissions": ["realtime.data"], "optionalPermissions": ["realtime.direct"],
    });
    let mut table = Table::with(&manifest, |_| {}).await;
    let alice = table.scene.alice.clone();
    let _orders = run_program(&table);
    let allow = json!({ "optionalPermissions": { "realtime.direct": true } });
    alice.patch("/api/admin/games/dice", &allow).await.ok();

    let made = table.open(&alice).await.ok();
    alice_shows(&mut table, "r1").await;
    let admission = enter(&table, &alice, "r1").await.ok();

    assert_eq!(
        made["features"],
        json!({ "realtime": 1, "realtimeDirect": 1 })
    );
    assert!(admission["stun"].as_str().unwrap().starts_with("stun:"));
}

#[tokio::test]
async fn whoever_takes_no_direct_connections_gets_none_and_the_others_keep_theirs() {
    let manifest = json!({
        "permissions": ["realtime.data"], "optionalPermissions": ["realtime.direct"],
    });
    let mut table = Table::with(&manifest, |_| {}).await;
    let (alice, bob) = (table.scene.alice.clone(), table.scene.bob.clone());
    let _orders = run_program(&table);
    let allow = json!({ "optionalPermissions": { "realtime.direct": true } });
    alice.patch("/api/admin/games/dice", &allow).await.ok();
    let refuse = json!({ "directConnections": false });
    let account = alice.patch("/api/users/@me", &refuse).await.ok();
    assert_eq!(account["directConnections"], false);

    let made = table.open(&alice).await.ok();
    alice_shows(&mut table, "r1").await;
    let admission = enter(&table, &alice, "r1").await.ok();

    assert_eq!(made["features"], json!({ "realtime": 1 }));
    assert_eq!(admission["stun"], Value::Null);
    let rooms = format!("/api/channels/{}/games", table.channel);
    let features = |answer: Value| answer["rooms"][0]["features"].clone();
    assert_eq!(
        features(alice.get(&rooms).await.ok()),
        json!({ "realtime": 1 })
    );
    assert_eq!(
        features(bob.get(&rooms).await.ok()),
        json!({ "realtime": 1, "realtimeDirect": 1 })
    );
}

#[tokio::test]
async fn a_game_that_does_not_connect_its_players_has_no_real_time() {
    let mut table = Table::new().await;
    let _orders = run_program(&table);
    let alice = table.scene.alice.clone();
    table.open(&alice).await.ok();
    alice_shows(&mut table, "r1").await;

    let refused = enter(&table, &alice, "r1").await;

    assert_eq!(refused.refusal(), (403, "forbidden".to_owned()));
    assert_eq!(installed(&alice).await["optionalPermissions"], json!([]));
}

#[tokio::test]
async fn whoever_closes_the_game_or_leaves_the_call_is_out() {
    let (mut table, mut orders, arena) = played(&json!({ "permissions": ["realtime.data"] })).await;
    let alice = table.scene.alice.clone();
    let player = alice.id.parse().unwrap();

    // Nothing changes while the room stays open.
    alice_shows(&mut table, "r1").await;
    assert_eq!(told(&mut orders), []);
    alice_shows(&mut table, "r2").await;
    assert_eq!(told(&mut orders), [ToPlay::Remove { arena, player }]);

    alice_shows(&mut table, "r1").await;
    enter(&table, &alice, "r1").await.ok();
    told(&mut orders);
    table.alice.send(&json!({ "type": "voice_leave" })).await;
    table.alice.wait_for("voice_state_update").await;

    assert_eq!(told(&mut orders), [ToPlay::Remove { arena, player }]);
    let refused = enter(&table, &alice, "r1").await;
    assert_eq!(refused.refusal(), (403, "game_voice_required".to_owned()));
}

#[tokio::test]
async fn a_room_that_is_over_is_over_for_its_players_too() {
    let (table, mut orders, arena) = played(&json!({ "permissions": ["realtime.data"] })).await;

    table
        .act(&table.scene.alice, &json!({ "act": "~e" }))
        .await
        .ok();
    table.server.app.tick_games().await;

    assert_eq!(told(&mut orders), [ToPlay::Close { arena }]);
}

#[tokio::test]
async fn a_game_and_its_rules_talk_to_each_other() {
    let mut table = Table::new().await;
    let alice = table.scene.alice.clone();
    let mut orders = run_program(&table);
    let mut changes = with_rules();
    changes["version"] = json!("2.0.0");
    let mut package = files();
    package.push(("rules.wasm", b"rules".to_vec()));
    let url = table.publisher.publish_files(&changes, &package);
    assert_eq!(alice.delete("/api/admin/games/dice").await.status, 204);
    install(&alice, &url).await.ok();

    let made = table.open(&alice).await.ok();
    assert_eq!(
        made["features"],
        json!({ "realtime": 1, "realtimeSimulation": 1 })
    );
    let message = json!({ "round": 1 });
    table
        .ask("tellSimulation", json!(["r1", message]))
        .await
        .ok();
    let refused = table.ask("tellSimulation", json!(["r2", message])).await;
    assert_eq!(refused.status, 500);

    let first = told(&mut orders);
    let ToPlay::Open { arena, simulation } = &first[0] else {
        panic!("{first:?}");
    };
    let arena = *arena;
    let module = &simulation.as_ref().unwrap().module;
    assert_eq!(std::fs::read(module).unwrap(), b"rules");
    assert_eq!(first[1], ToPlay::Tell { arena, message });

    // The game does what its rules say, which is to close the room.
    alice_shows(&mut table, "r1").await;
    table.server.app.heard_from_play(FromPlay::Said {
        arena,
        message: json!({ "act": "~e" }),
    });
    until(async || {
        table.server.app.tick_games().await;
        table.rooms().await == json!([])
    })
    .await;
}

#[tokio::test]
async fn a_package_without_the_rules_is_not_installed() {
    let table = Table::new().await;
    let mut changes = with_rules();
    changes["id"] = json!("chess");

    let refused = install(&table.scene.alice, &table.publisher.publish(&changes)).await;

    assert_eq!(refused.refusal(), (400, "game_bundle_invalid".to_owned()));
}
