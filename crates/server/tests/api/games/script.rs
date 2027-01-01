//! Games in JavaScript, as they were for the server before this one.

use std::{env, fs, path::PathBuf};

use serde_json::{Value, json};

use super::{
    Publisher, Table,
    fixture::files,
    install,
    install::{games_in, names, restarted},
    local,
};
use crate::common::TestServer;

/// Everything a published game uses of the interface for plugins, version 1.
const GAME: &str = r"
const rooms = new Map();
export function createGamePlugin(host) {
  return {
    createRoom(channelId, userId, body, query) {
      const roomId = crypto.randomUUID();
      rooms.set(roomId, { channelId, players: [userId], ticks: 0 });
      host.log.info('a room', { roomId });
      return { roomId, result: { body, query, space: host.getChannelSpaceId(channelId) } };
    },
    getState(roomId) {
      const { players, ticks } = rooms.get(roomId);
      return { players: host.getProfiles(host.getChannelSpaceId(rooms.get(roomId).channelId), players), ticks };
    },
    handleCommand(roomId, channelId, userId, body) {
      if (body.act === 'full') throw new Error('juno_full');
      if (body.act === 'wrong') host.progression.settleRound({ roundId: 'x' });
      host.notifyChannel(channelId, roomId, true);
      return { inVoice: host.isUserInVoice(channelId, userId) };
    },
    listRooms(channelId) {
      return [...rooms].filter(([, room]) => room.channelId === channelId)
        .map(([roomId, room]) => ({ roomId, playerCount: room.players.length }));
    },
    tick() { for (const room of rooms.values()) room.ticks += 1; },
    dispose() {},
  };
}
";

fn engine() -> Option<PathBuf> {
    let built = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../target/wasm32-wasip1/game-engine/veyvox-game-js.wasm"
    );
    let path = env::var_os("GAME_ENGINE").map_or_else(|| built.into(), PathBuf::from);
    path.exists().then_some(path)
}

fn manifest() -> Value {
    json!({
        "apiVersion": 1,
        "entry": {
            "server": "server.mjs", "client": "web/index.html",
            "icon": "web/icon.webp", "cover": "web/cover.webp",
        },
    })
}

#[tokio::test]
async fn a_game_in_javascript_is_played() {
    let Some(engine) = engine() else {
        eprintln!(
            "left out: build the engine with \
             cargo build -p veyvox-game-js --profile game-engine --target wasm32-wasip1"
        );
        return;
    };
    let mut table = Table::with(&json!({}), |config| {
        config.settings.games.engine = Some(engine);
    })
    .await;
    let alice = table.scene.alice.clone();
    let mut changes = manifest();
    changes["id"] = json!("script");
    let mut files = files();
    files.push(("server.mjs", GAME.into()));
    let url = table.publisher.publish_files(&changes, &files);
    install(&alice, &url).await.ok();
    let rooms = format!("/api/channels/{}/games/script/rooms", table.channel);

    let made = alice
        .post(&format!("{rooms}?a=b"), &json!({ "size": 4 }))
        .await
        .ok();

    assert_eq!(
        made["result"],
        json!({ "body": { "size": 4 }, "query": { "a": "b" }, "space": table.space })
    );
    let room = format!("{rooms}/{}", made["roomId"].as_str().unwrap());
    table.server.app.tick_games().await;
    let state = alice.get(&room).await.ok();
    assert_eq!(state["ticks"], 1);
    assert_eq!(state["players"][&alice.id]["username"], "alice");
    let done = alice.post(&room, &json!({ "act": "play" })).await.ok();
    assert_eq!(done, json!({ "inVoice": true }));
    table.bob.wait_for("game_updated").await;
    for (act, code) in [("full", "juno_full"), ("wrong", "invalid_body")] {
        let refused = alice.post(&room, &json!({ "act": act })).await;
        assert_eq!(refused.refusal(), (400, code.to_owned()));
    }
}

#[tokio::test]
async fn the_engine_is_ready_before_somebody_opens_a_room() {
    let Some(engine) = engine() else {
        eprintln!("left out: there is no engine");
        return;
    };
    let server = TestServer::start_with(|config| {
        local(config);
        config.settings.games.engine = Some(engine);
    })
    .await;
    let alice = server.person("alice").await;
    let publisher = Publisher::start().await;
    let mut files = files();
    files.push(("server.mjs", GAME.into()));
    install(&alice, &publisher.publish_files(&manifest(), &files))
        .await
        .ok();
    let compiled = games_in(&server).join(".engine");
    fs::remove_dir_all(&compiled).unwrap();

    restarted(&server, |_| {}).await.prepare_games().await;

    assert_eq!(names(compiled).len(), 1);
}

#[tokio::test]
async fn without_a_game_that_needs_it_the_engine_is_not_compiled() {
    let server = TestServer::start_with(|config| {
        local(config);
        config.settings.games.engine = engine();
    })
    .await;
    let alice = server.person("alice").await;
    let publisher = Publisher::start().await;
    install(&alice, &publisher.publish(&json!({}))).await.ok();

    restarted(&server, |_| {}).await.prepare_games().await;

    assert!(!games_in(&server).join(".engine").exists());
}

#[tokio::test]
async fn a_server_without_the_engine_says_so() {
    let server = TestServer::start_with(|config| {
        local(config);
        config.settings.games.engine = None;
    })
    .await;
    let alice = server.person("alice").await;
    let publisher = Publisher::start().await;
    let mut files = files();
    files.push(("server.mjs", GAME.into()));

    let refused = install(&alice, &publisher.publish_files(&manifest(), &files)).await;

    assert_eq!(refused.refusal(), (400, "game_bundle_invalid".to_owned()));
    let reason = refused.json()["details"]["reason"].clone();
    assert!(reason.as_str().unwrap().contains("GAME_ENGINE"), "{reason}");
}
