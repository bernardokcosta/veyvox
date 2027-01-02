//! Bringing games to the instance, and what admins and spaces decide about them.

use std::{fs, path::PathBuf};

use base64::{Engine as _, prelude::BASE64_STANDARD};
use ring::signature::{Ed25519KeyPair, KeyPair as _};
use serde_json::{Value, json};
use veyvox_services::App;
use veyvox_store::{Options, Store};

use super::{
    Table,
    fixture::{Publisher, files, hash, pack},
    install, installed, local, show,
};
use crate::{
    common::TestServer,
    raw::{fetch, send},
};

/// What stands before every script of a game.
const NO_CONNECTIONS: &str =
    "delete globalThis.RTCPeerConnection;delete globalThis.webkitRTCPeerConnection;";

pub(super) fn games_in(server: &TestServer) -> PathBuf {
    server.directory.path().join("games")
}

pub(super) fn names(directory: PathBuf) -> Vec<String> {
    let mut names: Vec<_> = fs::read_dir(directory)
        .into_iter()
        .flatten()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

#[tokio::test]
async fn an_admin_sees_what_a_game_asks_for_before_anything_of_it_is_here() {
    let server = TestServer::start_with(local).await;
    let alice = server.person("alice").await;
    let publisher = Publisher::start().await;
    let url = publisher.publish(&json!({
        "permissions": ["realtime.data", "voice.presence"],
    }));

    let answer = alice
        .post("/api/admin/games/preview", &json!({ "manifestUrl": url }))
        .await
        .ok();

    let preview = &answer["preview"];
    let hash = preview["manifestHash"].as_str().unwrap();
    assert_eq!(hash.len(), 64);
    assert_eq!(
        *preview,
        json!({
            "id": "dice", "name": "Dice", "version": "1.0.0", "description": "Roll them.", "author": "alice",
            "permissions": ["voice.presence", "realtime.data"],
            "signed": false, "manifestHash": hash,
        })
    );
    assert_eq!(publisher.answers(), [("/dice.json".to_owned(), 200)]);
    assert!(!games_in(&server).exists());
}

#[tokio::test]
async fn an_installed_game_is_on_the_list_and_serves_its_pages() {
    let server = TestServer::start_with(local).await;
    let alice = server.person("alice").await;
    let publisher = Publisher::start().await;
    let url = publisher.publish(&json!({ "version": "1.0.0+7" }));

    let answer = install(&alice, &url).await;

    assert_eq!(answer.status, 201);
    let game = answer.ok()["game"].clone();
    assert_eq!(installed(&alice).await, game);
    let times = ["installedAt", "updatedAt", "lastCheckedAt"];
    for time in times {
        let time = game[time].as_str().unwrap();
        assert!(time.len() == 24 && time.ends_with('Z'), "{time}");
    }
    let mut rest = game;
    for time in times {
        rest.as_object_mut().unwrap().remove(time);
    }
    assert_eq!(
        rest,
        json!({
            "id": "dice", "manifestUrl": url, "name": "Dice", "version": "1.0.0+7",
            "description": "Roll them.", "author": "alice", "license": "MIT", "homepage": null,
            "minPlayers": 1, "maxPlayers": 4, "capabilities": { "ranking": true },
            "autoUpdate": true, "enabledByDefault": true, "status": "installed", "lastError": null,
            "hasIcon": true, "hasCover": true, "disabled": false, "previousVersion": null,
            "permissions": ["voice.presence", "profiles.read", "ranking.read", "ranking.write"],
            "pendingUpdate": null,
        })
    );

    let page = fetch(&server, "/api/games/dice/v/1.0.0+7/assets/index.html").await;
    assert_eq!(
        (page.status, &page.body[..]),
        (200, &b"<!doctype html>"[..])
    );
    assert_eq!(
        page.header("content-type"),
        Some("text/html; charset=utf-8")
    );
    assert_eq!(page.header("cache-control"), Some("no-cache"));
    assert_eq!(page.header("x-frame-options"), Some("SAMEORIGIN"));
    assert_eq!(page.header("access-control-allow-origin"), Some("*"));
    let policy = page.header("content-security-policy").unwrap();
    assert!(
        policy.contains("script-src http://localhost/api/games/dice/v/1.0.0+7/assets/ ")
            && policy.contains("style-src http://localhost "),
        "{policy}"
    );
    assert!(
        policy.contains("connect-src http://localhost/api/games/dice/v/1.0.0+7/assets/ "),
        "{policy}"
    );

    let script = fetch(&server, "/api/games/dice/v/1.0.0+7/assets/app.js").await;
    assert_eq!(
        (script.status, &script.body[..]),
        (200, [NO_CONNECTIONS, "play()"].concat().as_bytes())
    );
    assert_eq!(
        script.header("cache-control"),
        Some("public, max-age=31536000, immutable")
    );
    for (path, content) in [("icon", "icon"), ("cover", "cover")] {
        let picture = fetch(&server, &format!("/api/games/dice/{path}?v=1.0.0%2B7")).await;
        assert_eq!(picture.body, content.as_bytes());
        assert_eq!(picture.header("cache-control"), Some("no-cache"));
        assert_eq!(picture.header("content-type"), Some("image/webp"));
    }
}

#[tokio::test]
async fn a_script_of_a_game_is_sent_whole_and_cannot_connect_by_itself() {
    let server = TestServer::start_with(local).await;
    let alice = server.person("alice").await;
    let publisher = Publisher::start().await;
    install(&alice, &publisher.publish(&json!({}))).await.ok();

    let script = fetch(&server, "/api/games/dice/v/1.0.0/assets/strict.mjs").await;

    let whole = ["\"use strict\";", NO_CONNECTIONS, "'use strict'; play()"].concat();
    assert_eq!(script.body, whole.as_bytes());
    assert_eq!(
        script.header("content-length"),
        Some(whole.len().to_string().as_str())
    );
}

#[tokio::test]
async fn every_game_finds_the_way_to_veyvox_in_its_folder() {
    let server = TestServer::start_with(local).await;
    let alice = server.person("alice").await;
    let publisher = Publisher::start().await;
    let mut files = files();
    files.push(("web/veyvox.js", b"an old one".to_vec()));
    let url = publisher.publish_files(&json!({}), &files);
    install(&alice, &url).await.ok();

    let module = fetch(&server, "/api/games/dice/v/1.0.0/assets/veyvox.js").await;

    assert_eq!(module.status, 200);
    let text = String::from_utf8(module.body.clone()).unwrap();
    assert!(text.contains("export function open()"));
    assert_eq!(
        module.header("content-type"),
        Some("application/javascript; charset=utf-8")
    );
    // It changes with the server, and its address does not.
    assert_eq!(module.header("cache-control"), Some("no-cache"));
    assert_eq!(module.header("access-control-allow-origin"), Some("*"));
}

#[tokio::test]
async fn only_the_pages_of_a_game_can_be_asked_for() {
    let server = TestServer::start_with(local).await;
    let alice = server.person("alice").await;
    let publisher = Publisher::start().await;
    install(&alice, &publisher.publish(&json!({}))).await.ok();

    for path in [
        "dice/v/1.0.0/assets/missing.js",
        "dice/v/1.0.0/assets/../server.wasm",
        "dice/v/1.0.0/assets/..%2Fserver.wasm",
        "dice/v/1.0.0/assets/..%5Cserver.wasm",
        "dice/v/1.0.0/assets/%2e%2e/.veyvox-manifest.json",
        "dice/v/1.0.0/assets/C:/x",
        "dice/v/..%2F1.0.0/assets/index.html",
        "dice/v/1.0.1/assets/index.html",
        "dice/v/1.0.1/assets/veyvox.js",
        "other/v/1.0.0/assets/index.html",
        "other/icon",
    ] {
        let answer = fetch(&server, &format!("/api/games/{path}")).await;
        assert_eq!(
            answer.refusal(),
            (404, "file_not_found".to_owned()),
            "{path}"
        );
    }

    let part = send(
        server.address,
        "GET",
        "/api/games/dice/v/1.0.0/assets/cover.webp",
        &[("Range", "bytes=0-3")],
        &[],
    )
    .await;
    assert_eq!((part.status, &part.body[..]), (206, &b"cove"[..]));
}

#[tokio::test]
async fn only_admins_manage_games() {
    let server = TestServer::start_with(local).await;
    let (alice, bob) = (server.person("alice").await, server.person("bob").await);
    let publisher = Publisher::start().await;
    let url = publisher.publish(&json!({}));
    install(&alice, &url).await.ok();
    let body = json!({ "manifestUrl": url });

    for answer in [
        bob.get("/api/admin/games").await,
        bob.post("/api/admin/games", &body).await,
        bob.post("/api/admin/games/preview", &body).await,
        bob.post("/api/admin/games/dice/update", &json!({})).await,
        bob.post("/api/admin/games/dice/rollback", &json!({})).await,
        bob.patch("/api/admin/games/dice", &json!({ "disabled": true }))
            .await,
        bob.delete("/api/admin/games/dice").await,
    ] {
        assert_eq!(answer.refusal(), (403, "forbidden".to_owned()));
    }
}

#[tokio::test]
async fn only_the_manifest_an_admin_saw_is_installed() {
    let server = TestServer::start_with(local).await;
    let alice = server.person("alice").await;
    let publisher = Publisher::start().await;
    let url = publisher.publish(&json!({}));
    let seen = alice
        .post("/api/admin/games/preview", &json!({ "manifestUrl": url }))
        .await
        .ok()["preview"]["manifestHash"]
        .clone();
    let request = json!({ "manifestUrl": url, "manifestHash": seen });

    publisher.publish(&json!({ "version": "1.0.1" }));
    let changed = alice.post("/api/admin/games", &request).await;
    publisher.publish(&json!({}));
    let same = alice.post("/api/admin/games", &request).await;

    assert_eq!(changed.refusal(), (409, "game_manifest_changed".to_owned()));
    assert_eq!(same.status, 201);
}

#[tokio::test]
async fn a_game_that_is_not_what_it_says_is_not_installed_and_leaves_nothing() {
    let server = TestServer::start_with(local).await;
    let alice = server.person("alice").await;
    let publisher = Publisher::start().await;
    let without = |name: &str| {
        let files = files().into_iter().filter(|(other, _)| *other != name);
        files.collect()
    };
    let with = |name, content: &[u8]| {
        let mut files = files();
        files.retain(|(other, _)| *other != name);
        files.push((name, content.to_vec()));
        files
    };

    for (what, changes, files) in [
        (
            "hash",
            json!({ "bundle": { "sha256": "0".repeat(64) } }),
            files(),
        ),
        ("shorter", json!({ "bundle": { "sizeBytes": 10 } }), files()),
        (
            "longer",
            json!({ "bundle": { "sizeBytes": 1_000_000 } }),
            files(),
        ),
        (
            "gone",
            json!({ "bundle": { "url": publisher.url("/gone") } }),
            files(),
        ),
        ("no server", json!({}), without("server.wasm")),
        ("no page", json!({}), without("web/index.html")),
        ("no module", json!({}), with("server.wasm", b"oops")),
        (
            "ends at once",
            json!({}),
            with("server.wasm", b"\0asm\x01\0\0\0"),
        ),
        ("escapes", json!({}), with("../evil", b"")),
        (
            "neither",
            json!({ "entry": {
                "server": "server.py", "client": "web/index.html", "icon": "web/icon.webp", "cover": "web/cover.webp",
            } }),
            with("server.py", b"print()"),
        ),
    ] {
        let url = publisher.publish_files(&changes, &files);
        let answer = install(&alice, &url).await;

        assert_eq!(
            answer.refusal(),
            (400, "game_bundle_invalid".to_owned()),
            "{what}"
        );
        let reason = answer.json()["details"]["reason"].clone();
        assert_ne!(reason.as_str().unwrap_or_default(), "", "{what}");
        assert_eq!(names(games_in(&server).join("dice")), [""; 0], "{what}");
    }
    assert_eq!(installed(&alice).await, Value::Null);
    assert!(!games_in(&server).join("evil").exists());
}

#[tokio::test]
async fn an_address_without_a_manifest_is_refused() {
    let server = TestServer::start_with(local).await;
    let alice = server.person("alice").await;
    let publisher = Publisher::start().await;
    publisher.put("/page", b"<html>".to_vec());
    publisher.put("/long", vec![b' '; 512_001]);

    for (url, code) in [
        (publisher.url("/gone"), "game_manifest_invalid"),
        (publisher.url("/page"), "game_manifest_invalid"),
        (publisher.url("/long"), "game_manifest_invalid"),
        ("file:///etc/passwd".to_owned(), "game_manifest_invalid"),
        ("dice".to_owned(), "game_manifest_invalid"),
        (String::new(), "validation_failed"),
        (format!("http://{}", "a".repeat(2048)), "validation_failed"),
    ] {
        let answer = install(&alice, &url).await;
        assert_eq!(answer.refusal(), (400, code.to_owned()), "{url}");
    }
}

#[tokio::test]
async fn games_do_not_come_from_this_machine_unless_the_operator_wants_it() {
    let server = TestServer::start_with(|config| {
        local(config);
        config.settings.games.from_this_machine = false;
    })
    .await;
    let alice = server.person("alice").await;
    let publisher = Publisher::start().await;

    let answer = install(&alice, &publisher.publish(&json!({}))).await;

    assert_eq!(answer.refusal(), (400, "game_manifest_invalid".to_owned()));
    assert_eq!(publisher.answers(), []);
}

#[tokio::test]
async fn an_id_and_an_address_belong_to_one_game() {
    let server = TestServer::start_with(local).await;
    let alice = server.person("alice").await;
    let publisher = Publisher::start().await;
    let url = publisher.publish(&json!({}));
    install(&alice, &url).await.ok();

    let again = install(&alice, &url).await;
    let manifest = publisher.manifest(&json!({}), &files());
    publisher.put("/copy.json", manifest.to_string().into_bytes());
    let same_id = install(&alice, &publisher.url("/copy.json")).await;
    let other = publisher.manifest(&json!({ "id": "other" }), &files());
    publisher.put("/dice.json", other.to_string().into_bytes());
    let same_address = install(&alice, &url).await;

    for answer in [again, same_id, same_address] {
        assert_eq!(answer.refusal(), (409, "game_already_installed".to_owned()));
    }
}

/// What a manifest says when somebody signed it.
fn signature(seed: u8, version: &str) -> Value {
    const PREFIX: [u8; 12] = [48, 42, 48, 5, 6, 3, 43, 101, 112, 3, 33, 0];
    let pair = Ed25519KeyPair::from_seed_unchecked(&[seed; 32]).unwrap();
    let hash = hash(&pack(&files()));
    let signed = pair.sign(format!("dice\n{version}\n{hash}").as_bytes());
    json!({
        "publicKey": BASE64_STANDARD.encode([&PREFIX, pair.public_key().as_ref()].concat()),
        "value": BASE64_STANDARD.encode(signed),
    })
}

#[tokio::test]
async fn who_signed_a_game_first_signs_its_updates() {
    let server = TestServer::start_with(local).await;
    let alice = server.person("alice").await;
    let publisher = Publisher::start().await;
    let url = publisher.publish(&json!({ "signature": signature(1, "1.0.0") }));
    let request = json!({ "manifestUrl": url });
    let preview = alice.post("/api/admin/games/preview", &request).await.ok();
    assert_eq!(preview["preview"]["signed"], true);
    install(&alice, &url).await.ok();
    let update = async || alice.post("/api/admin/games/dice/update", &json!({})).await;

    publisher.publish(&json!({ "version": "1.1.0" }));
    let unsigned = update().await;
    publisher.publish(&json!({ "version": "1.1.0", "signature": signature(2, "1.1.0") }));
    let other = update().await;
    publisher.publish(&json!({ "version": "1.1.0", "signature": signature(1, "1.1.0") }));
    let same = update().await;

    for refused in [unsigned, other] {
        assert_eq!(refused.refusal(), (409, "game_update_failed".to_owned()));
    }
    assert_eq!(same.ok()["game"]["version"], "1.1.0");
}

#[tokio::test]
async fn a_space_decides_which_games_its_people_can_play() {
    let mut table = Table::new().await;
    let (space, alice) = (table.space.clone(), table.scene.alice.clone());
    let own = format!("/api/spaces/{space}/games");
    let available = format!("{own}/available");

    let games = alice.get(&own).await.ok()["games"].clone();
    assert_eq!(
        games,
        json!([{
            "id": "dice", "name": "Dice", "version": "1.0.0", "description": "Roll them.", "author": "alice",
            "minPlayers": 1, "maxPlayers": 4, "capabilities": { "ranking": true },
            "iconUrl": "/api/games/dice/icon?v=1.0.0", "coverUrl": "/api/games/dice/cover?v=1.0.0",
            "enabled": true, "enabledByDefault": true, "status": "installed",
        }])
    );
    let seen = table.scene.bob.get(&available).await.ok()["games"].clone();
    assert_eq!(seen[0]["id"], "dice");
    assert_eq!(seen[0]["enabled"], Value::Null);

    let off = alice
        .patch(&format!("{own}/dice"), &json!({ "enabled": false }))
        .await
        .ok();
    assert_eq!(off["game"]["enabled"], false);
    let told = table.bob.wait_for("space_games_updated").await;
    assert_eq!(told["spaceId"], json!(space));
    assert_eq!(
        table.scene.bob.get(&available).await.ok()["games"],
        json!([])
    );
    let refused = table.open(&table.scene.bob).await;
    assert_eq!(refused.refusal(), (403, "game_disabled".to_owned()));

    for (answer, code) in [
        (table.scene.bob.get(&own).await, (403, "missing_permission")),
        (
            table
                .scene
                .bob
                .patch(&format!("{own}/dice"), &json!({ "enabled": true }))
                .await,
            (403, "missing_permission"),
        ),
        (
            alice
                .patch(&format!("{own}/chess"), &json!({ "enabled": true }))
                .await,
            (404, "game_not_found"),
        ),
        (
            alice.patch(&format!("{own}/dice"), &json!({})).await,
            (400, "validation_failed"),
        ),
    ] {
        assert_eq!(answer.refusal(), (code.0, code.1.to_owned()));
    }
    let carol = table.server.person("carol").await;
    let outside = carol.get(&available).await;
    assert_eq!(outside.refusal(), (403, "forbidden".to_owned()));
}

#[tokio::test]
async fn a_game_that_is_off_for_the_instance_ends_and_is_seen_by_admins_only() {
    let mut table = Table::new().await;
    let alice = table.scene.alice.clone();
    table.open(&alice).await.ok();
    show(&mut table.alice, "r1").await;
    table.bob.wait_for("voice_status_update").await;

    let change = |disabled: bool| {
        let alice = alice.clone();
        async move {
            let change = json!({ "disabled": disabled });
            alice.patch("/api/admin/games/dice", &change).await.ok()["game"].clone()
        }
    };
    assert_eq!(change(true).await["disabled"], true);

    let status = table.bob.wait_for("voice_status_update").await;
    assert_eq!(status["game"], Value::Null);
    let ended = table.bob.wait_for("game_updated").await;
    assert_eq!(ended["roomListChanged"], true);
    table.bob.wait_for("space_games_updated").await;
    let path = format!("/api/spaces/{}/games", table.space);
    assert_eq!(alice.get(&path).await.ok()["games"], json!([]));
    let refused = table.open(&alice).await;
    assert_eq!(refused.refusal(), (403, "game_disabled".to_owned()));
    assert_eq!(table.server.app.games.counts().running, 0);

    change(false).await;
    table.open(&alice).await.ok();
}

#[tokio::test]
async fn what_an_admin_changes_is_what_is_on_the_list() {
    let server = TestServer::start_with(local).await;
    let alice = server.person("alice").await;
    let publisher = Publisher::start().await;
    install(&alice, &publisher.publish(&json!({}))).await.ok();
    let path = "/api/admin/games/dice";

    let change = json!({ "autoUpdate": false, "enabledByDefault": false });
    let game = alice.patch(path, &change).await.ok()["game"].clone();

    assert_eq!(game["autoUpdate"], false);
    assert_eq!(game["enabledByDefault"], false);
    assert_eq!(installed(&alice).await, game);
    for (path, change, code) in [
        (path, json!({}), (400, "no_fields_to_update")),
        (path, json!({ "name": "x" }), (400, "validation_failed")),
        (
            "/api/admin/games/chess",
            json!({ "autoUpdate": true }),
            (404, "game_not_found"),
        ),
        (
            "/api/admin/games/..%2F",
            json!({ "autoUpdate": true }),
            (404, "game_not_found"),
        ),
    ] {
        let answer = alice.patch(path, &change).await;
        assert_eq!(answer.refusal(), (code.0, code.1.to_owned()));
    }
}

#[tokio::test]
async fn a_removed_game_leaves_only_what_people_reached_in_it() {
    let mut table = Table::new().await;
    let alice = table.scene.alice.clone();
    table.open(&alice).await.ok();
    let round = json!([{
        "roundId": "one", "spaceId": table.space,
        "participants": [{ "userId": alice.id, "place": 1, "score": 9, "xp": 5, "outcome": "completed" }],
    }]);
    table.ask("progression.settleRound", round).await.ok();

    let removed = alice.delete("/api/admin/games/dice").await;

    assert_eq!((removed.status, removed.text.as_str()), (204, ""));
    table.bob.wait_for("space_games_updated").await;
    assert_eq!(installed(&alice).await, Value::Null);
    assert!(!games_in(&table.server).join("dice").exists());
    let page = fetch(&table.server, "/api/games/dice/v/1.0.0/assets/index.html").await;
    assert_eq!(page.status, 404);
    let gone = alice.get(&table.room_path()).await;
    assert_eq!(gone.refusal(), (404, "game_room_not_found".to_owned()));
    let again = alice.delete("/api/admin/games/dice").await;
    assert_eq!(again.refusal(), (404, "game_not_found".to_owned()));

    install(&alice, &table.publisher.url("/dice.json"))
        .await
        .ok();
    let path = format!("/api/spaces/{}/games/dice/ranking", table.space);
    assert_eq!(alice.get(&path).await.ok()["me"]["totalXp"], 5);
}

/// The same instance after a restart.
pub(super) async fn restarted(
    server: &TestServer,
    settings: impl FnOnce(&mut veyvox_services::Settings),
) -> App {
    let store = Store::open(&server.server.config.database, &Options::default()).unwrap();
    let mut config = server.app.settings.clone();
    settings(&mut config);
    let app = App::open(store, config).await.unwrap();
    app.start_games().await.unwrap();
    app
}

#[tokio::test]
async fn games_are_there_after_a_restart_and_what_nobody_needs_is_not() {
    let server = TestServer::start_with(local).await;
    let alice = server.person("alice").await;
    let publisher = Publisher::start().await;
    install(&alice, &publisher.publish(&json!({}))).await.ok();
    publisher.publish(&json!({ "version": "1.1.0" }));
    alice
        .post("/api/admin/games/dice/update", &json!({}))
        .await
        .ok();
    let games = games_in(&server);
    for stray in ["dice/0.9.0", "dice/1.2.0.unfinished"] {
        fs::create_dir_all(games.join(stray)).unwrap();
    }

    let app = restarted(&server, |_| {}).await;

    assert!(app.game_asset("dice", "1.1.0", "index.html").is_some());
    assert!(app.game_asset("dice", "1.0.0", "index.html").is_some());
    assert_eq!(names(games.join("dice")), ["1.0.0", "1.1.0"]);
    assert_eq!(app.games.counts().running, 0);
}

#[tokio::test]
async fn a_game_whose_files_are_gone_is_an_error_that_an_update_repairs() {
    let server = TestServer::start_with(local).await;
    let alice = server.person("alice").await;
    let publisher = Publisher::start().await;
    install(&alice, &publisher.publish(&json!({}))).await.ok();
    fs::remove_dir_all(games_in(&server)).unwrap();

    let app = restarted(&server, |_| {}).await;
    let alice_id = alice.id.parse().unwrap();

    let broken = app.installed_games(alice_id).await.unwrap().remove(0);
    assert_eq!(serde_json::to_value(broken.status).unwrap(), json!("error"));
    assert_eq!(
        broken.last_error.as_deref(),
        Some("Game files for v1.0.0 are missing")
    );
    let repaired = app
        .update_game(alice_id, "dice".to_owned(), [].into())
        .await
        .unwrap();
    assert_eq!(repaired.last_error, None);
    assert!(app.game_asset("dice", "1.0.0", "index.html").is_some());
}

#[tokio::test]
async fn a_new_instance_has_its_first_games_once() {
    let publisher = Publisher::start().await;
    let juno = publisher.publish(&json!({ "id": "juno", "name": "Juno" }));
    let jolf = publisher.url("/jolf.json");
    let server = TestServer::start_with(|config| {
        local(config);
        config.settings.games.juno = Some(juno);
        config.settings.games.jolf = Some(jolf);
    })
    .await;
    let alice = server.person("alice").await;

    server.app.start_games().await.unwrap();

    let games = alice.get("/api/admin/games").await.ok()["games"].clone();
    // Both can be from the same millisecond, so either can be the first of the list.
    let find = |id: &str| {
        let mut list = games.as_array().unwrap().iter();
        list.find(|game| game["id"] == id).unwrap()
    };
    let missing = find("jolf");
    assert_eq!(
        find("juno")["status"],
        "installed",
        "{}",
        find("juno")["lastError"]
    );
    assert_eq!(missing["status"], "error");
    assert_eq!(missing["name"], "JOLF");
    assert_eq!(missing["version"], "0.0.0");
    assert_ne!(missing["lastError"], Value::Null);

    // Published now, so an admin can try again.
    publisher.publish(&json!({ "id": "jolf", "name": "JOLF" }));
    let repaired = alice
        .post("/api/admin/games/jolf/update", &json!({}))
        .await
        .ok();
    assert_eq!(
        repaired["game"]["status"], "installed",
        "{}",
        repaired["game"]["lastError"]
    );

    assert_eq!(repaired["game"]["permissions"], find("juno")["permissions"]);

    alice.delete("/api/admin/games/juno").await;
    let app = restarted(&server, |_| {}).await;
    let games = app
        .installed_games(alice.id.parse().unwrap())
        .await
        .unwrap();
    assert_eq!(
        games.iter().map(|game| &game.id).collect::<Vec<_>>(),
        ["jolf"]
    );
}

#[tokio::test]
async fn a_game_for_an_older_veyvox_waits_for_its_update() {
    let server = TestServer::start_with(local).await;
    let alice = server.person("alice").await;
    let publisher = Publisher::start().await;
    install(&alice, &publisher.publish(&json!({}))).await.ok();
    let stored = games_in(&server).join("dice/1.0.0/.veyvox-manifest.json");
    let old = fs::read_to_string(&stored)
        .unwrap()
        .replace("\"api\":1", "\"schemaVersion\":1");
    fs::write(&stored, old).unwrap();

    let app = restarted(&server, |_| {}).await;

    let alice_id = alice.id.parse().unwrap();
    let waiting = app.installed_games(alice_id).await.unwrap().remove(0);
    assert_eq!(
        serde_json::to_value(waiting.status).unwrap(),
        json!("error")
    );
    assert!(waiting.last_error.unwrap().contains("older Veyvox"));
    assert!(app.game_asset("dice", "1.0.0", "index.html").is_none());

    publisher.publish(&json!({ "version": "2.0.0" }));
    app.update_games().await;

    let updated = app.installed_games(alice_id).await.unwrap().remove(0);
    assert_eq!(
        (updated.version.as_str(), updated.last_error),
        ("2.0.0", None)
    );
    assert!(app.game_asset("dice", "2.0.0", "index.html").is_some());
}
