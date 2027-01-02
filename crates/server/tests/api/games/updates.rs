//! New versions of games, and going back to old ones.

use serde_json::{Value, json};

use super::{Table, installed, until};
use crate::common::{Answer, Person};

async fn update(admin: &Person) -> Answer {
    admin.post("/api/admin/games/dice/update", &json!({})).await
}

#[tokio::test]
async fn a_newer_version_is_installed_and_no_other() {
    let mut table = Table::new().await;
    let alice = table.scene.alice.clone();
    table.publisher.answers();

    assert_eq!(update(&alice).await.ok()["game"]["version"], "1.0.0");
    assert_eq!(table.publisher.answers(), [("/dice.json".to_owned(), 304)]);

    table.publisher.publish(&json!({ "version": "0.9.0" }));
    assert_eq!(update(&alice).await.ok()["game"]["version"], "1.0.0");
    assert_eq!(table.publisher.answers(), [("/dice.json".to_owned(), 200)]);

    table
        .publisher
        .publish(&json!({ "version": "1.1.0", "name": "New dice" }));
    let game = update(&alice).await.ok()["game"].clone();
    assert_eq!(
        (&game["version"], &game["name"], &game["previousVersion"]),
        (&json!("1.1.0"), &json!("New dice"), &json!("1.0.0"))
    );
    table.bob.wait_for("space_games_updated").await;
    assert_eq!(table.open(&alice).await.ok()["version"], "1.1.0");
}

#[tokio::test]
async fn rooms_go_on_with_the_version_they_began_with() {
    let mut table = Table::new().await;
    let alice = table.scene.alice.clone();
    table.open(&alice).await.ok();
    let old = table
        .server
        .app
        .game_asset("dice", "1.0.0", "index.html")
        .unwrap();
    for version in ["1.1.0", "1.2.0"] {
        table.publisher.publish(&json!({ "version": version }));
        update(&alice).await.ok();
    }

    alice.get(&table.room_path()).await.ok();
    assert!(old.exists());
    table.act(&alice, &json!({ "act": "~e" })).await.ok();
    table.server.app.tick_games().await;

    let gone = alice.get(&table.room_path()).await;
    assert_eq!(gone.refusal(), (404, "game_room_not_found".to_owned()));
    until(async || !old.exists()).await;
    assert_eq!(installed(&alice).await["previousVersion"], "1.1.0");
    assert!(
        table
            .server
            .app
            .game_asset("dice", "1.1.0", "index.html")
            .is_some()
    );
    table.alice.drain().await;
}

#[tokio::test]
async fn an_update_that_needs_more_waits_for_an_admin() {
    let table = Table::with(&json!({ "permissions": ["ranking.read"] }), |_| {}).await;
    let alice = &table.scene.alice;
    let asked = json!(["voice.presence", "ranking.read"]);
    table
        .publisher
        .publish(&json!({ "version": "1.1.0", "permissions": asked }));

    table.server.app.update_games().await;

    let waiting = installed(alice).await;
    assert_eq!(waiting["version"], "1.0.0");
    let pending = json!({ "version": "1.1.0", "permissions": ["voice.presence"] });
    assert_eq!(waiting["pendingUpdate"], pending);
    assert_eq!(update(alice).await.ok()["game"]["pendingUpdate"], pending);

    let agreed = json!({ "permissions": ["voice.presence"] });
    let game = alice
        .post("/api/admin/games/dice/update", &agreed)
        .await
        .ok()["game"]
        .clone();
    assert_eq!(game["version"], "1.1.0");
    assert_eq!(game["permissions"], asked);
    assert_eq!(game["pendingUpdate"], Value::Null);
    let nonsense = json!({ "permissions": ["files.read"] });
    let refused = alice.post("/api/admin/games/dice/update", &nonsense).await;
    assert_eq!(refused.refusal(), (400, "validation_failed".to_owned()));
}

#[tokio::test]
async fn games_update_themselves_except_if_an_admin_does_not_want_it() {
    let mut table = Table::new().await;
    let alice = table.scene.alice.clone();
    let path = "/api/admin/games/dice";
    table.publisher.publish(&json!({ "version": "1.1.0" }));

    alice
        .patch(path, &json!({ "autoUpdate": false }))
        .await
        .ok();
    table.server.app.update_games().await;
    assert_eq!(installed(&alice).await["version"], "1.0.0");

    let off = json!({ "autoUpdate": true, "disabled": true });
    alice.patch(path, &off).await.ok();
    table.server.app.update_games().await;
    assert_eq!(installed(&alice).await["version"], "1.0.0");

    alice.patch(path, &json!({ "disabled": false })).await.ok();
    table.bob.drain().await;
    table.server.app.update_games().await;
    assert_eq!(installed(&alice).await["version"], "1.1.0");
    table.bob.wait_for("space_games_updated").await;
}

#[tokio::test]
async fn an_update_that_fails_leaves_the_game_as_it_is_and_says_why() {
    let table = Table::new().await;
    let alice = &table.scene.alice;
    let broken = json!({ "version": "1.1.0", "bundle": { "sha256": "0".repeat(64) } });
    table.publisher.publish(&broken);

    let refused = update(alice).await;

    assert_eq!(refused.refusal(), (409, "game_update_failed".to_owned()));
    let game = installed(alice).await;
    assert_eq!(game["version"], "1.0.0");
    assert_eq!(game["status"], "installed");
    assert_eq!(game["lastError"], refused.json()["details"]["reason"]);
    table.open(alice).await.ok();

    // The next one is fine, although it has the same number.
    table.publisher.publish(&json!({ "version": "1.1.0" }));
    let game = update(alice).await.ok()["game"].clone();
    assert_eq!(
        (&game["version"], &game["lastError"]),
        (&json!("1.1.0"), &Value::Null)
    );

    let other = table.publisher.manifest(
        &json!({ "id": "chess", "version": "2.0.0" }),
        &super::fixture::files(),
    );
    table
        .publisher
        .put("/dice.json", other.to_string().into_bytes());
    assert_eq!(update(alice).await.status, 409);
}

#[tokio::test]
async fn an_admin_can_go_back_once() {
    let table = Table::new().await;
    let alice = &table.scene.alice;
    let roll_back = async || {
        alice
            .post("/api/admin/games/dice/rollback", &json!({}))
            .await
    };
    let nothing = roll_back().await;
    table
        .publisher
        .publish(&json!({ "version": "1.1.0", "name": "New dice" }));
    update(alice).await.ok();
    table.open(alice).await.ok();

    let game = roll_back().await.ok()["game"].clone();

    assert_eq!(
        (&game["version"], &game["name"], &game["autoUpdate"]),
        (&json!("1.0.0"), &json!("Dice"), &json!(false))
    );
    assert_eq!(game["previousVersion"], Value::Null);
    let again = roll_back().await;
    for refused in [nothing, again] {
        assert_eq!(refused.refusal(), (409, "game_update_failed".to_owned()));
    }

    // The room of the version that was left goes on, and an update returns to it.
    alice.get(&table.room_path()).await.ok();
    table.publisher.answers();
    assert_eq!(update(alice).await.ok()["game"]["version"], "1.1.0");
    assert_eq!(table.publisher.answers(), [("/dice.json".to_owned(), 200)]);
    alice.get(&table.room_path()).await.ok();
}

#[tokio::test]
async fn an_update_for_another_api_is_refused_and_says_so() {
    let table = Table::new().await;
    let alice = &table.scene.alice;
    table
        .publisher
        .publish(&json!({ "version": "1.1.0", "api": 2 }));

    let refused = update(alice).await;

    assert_eq!(refused.status, 409);
    let game = installed(alice).await;
    assert_eq!(game["version"], "1.0.0");
    let reason = game["lastError"].as_str().unwrap();
    assert!(reason.contains("\"api\": 1"), "{reason}");
}
