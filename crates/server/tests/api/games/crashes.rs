//! Games that end by themselves, and games nobody plays.

use std::time::Duration;

use serde_json::{Value, json};
use tokio::time::sleep;

use super::{RESTART, Table, installed, show, until};

#[tokio::test]
async fn a_crash_ends_the_rooms_of_a_game_and_nothing_else() {
    let mut table = Table::new().await;
    let alice = table.scene.alice.clone();
    table.open(&alice).await.ok();
    show(&mut table.alice, "r1").await;
    table.bob.wait_for("voice_status_update").await;

    let crashed = table.act(&alice, &json!({ "act": "~c" })).await;

    assert_eq!(crashed.refusal(), (503, "game_crashed".to_owned()));
    let status = table.bob.wait_for("voice_status_update").await;
    assert_eq!(status["game"], Value::Null);
    let told = table.bob.wait_for("game_updated").await;
    assert_eq!(
        (&told["roomId"], &told["roomListChanged"]),
        (&json!("r1"), &json!(true))
    );
    let gone = alice.get(&table.room_path()).await;
    assert_eq!(gone.refusal(), (404, "game_room_not_found".to_owned()));

    let early = table.open(&alice).await;
    assert_eq!(early.refusal(), (503, "game_crashed".to_owned()));
    sleep(RESTART).await;
    table.open(&alice).await.ok();
    assert_eq!(installed(&alice).await["status"], "installed");
    let counts = table.server.app.games.counts();
    // One start was the trial.
    assert_eq!((counts.starts, counts.crashes), (3, 1));
}

#[tokio::test]
async fn a_game_that_keeps_crashing_stops_until_an_admin_tries_it_again() {
    let mut table = Table::with(&json!({}), |config| {
        config.settings.games.restart_wait = Duration::ZERO;
    })
    .await;
    let alice = table.scene.alice.clone();
    for crash in 1..=3 {
        let crashed = alice
            .post(&table.rooms_path(), &json!({ "act": "~c" }))
            .await;
        assert_eq!(crashed.refusal(), (503, "game_crashed".to_owned()));
        let app = table.server.app.clone();
        until(async || app.games.counts().crashes == crash).await;
    }
    table.bob.wait_for("space_games_updated").await;

    let game = installed(&alice).await;
    assert_eq!(game["status"], "error");
    let error = game["lastError"].as_str().unwrap();
    assert!(
        error.starts_with("Stopped after 3 crashes in 10 minutes: "),
        "{error}"
    );
    let refused = table.open(&alice).await;
    assert_eq!(refused.refusal(), (403, "game_disabled".to_owned()));

    for disabled in [true, false] {
        alice
            .patch("/api/admin/games/dice", &json!({ "disabled": disabled }))
            .await
            .ok();
    }
    let game = installed(&alice).await;
    assert_eq!(
        (&game["status"], &game["lastError"]),
        (&json!("installed"), &Value::Null)
    );
    // Somebody may open only a few rooms a minute.
    table.open(&table.scene.bob).await.ok();
}

#[tokio::test]
async fn a_game_without_rooms_stops_and_comes_back() {
    let table = Table::with(&json!({}), |config| {
        config.settings.games.idle = Duration::ZERO;
    })
    .await;
    let (app, alice) = (&table.server.app, &table.scene.alice);
    let running = || app.games.counts().running;
    assert_eq!(running(), 0);

    table.open(alice).await.ok();
    app.tick_games().await;
    assert_eq!((running(), app.games.counts().rooms), (1, 1));

    table.act(alice, &json!({ "act": "~e" })).await.ok();
    app.tick_games().await;
    assert_eq!((running(), app.games.counts().rooms), (0, 0));

    table.open(alice).await.ok();
    assert_eq!(running(), 1);
    app.stop_games().await;
    assert_eq!(running(), 0);
}
