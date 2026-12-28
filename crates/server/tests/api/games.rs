//! Games: installing them, and playing them in a call.

mod crashes;
mod fixture;
mod install;
mod progression;
mod realtime;
mod rooms;
mod script;
mod updates;

use std::time::Duration;

use serde_json::{Value, json};
use tokio::time::{sleep, timeout};
use veyvox::config::Config;

use self::fixture::Publisher;
use crate::{
    common::{Answer, Person, Socket, TestServer},
    voice::{Scene, join, status},
};

/// How long a game that crashed waits. Long enough to notice.
const RESTART: Duration = Duration::from_millis(300);

/// A server that has games from this machine and none by itself.
fn local(config: &mut Config) {
    let games = &mut config.settings.games;
    games.from_this_machine = true;
    games.juno = None;
    games.jolf = None;
    games.restart_wait = RESTART;
}

/// Alice, who administers the instance, and Bob are in a call. The game is installed.
struct Table {
    scene: Scene,
    publisher: Publisher,
    alice: Socket,
    bob: Socket,
}

impl std::ops::Deref for Table {
    type Target = Scene;

    fn deref(&self) -> &Scene {
        &self.scene
    }
}

impl Table {
    async fn new() -> Self {
        Self::with(&json!({}), |_| {}).await
    }

    /// The game has these changes to its manifest, and the server these to its settings.
    async fn with(manifest: &Value, change: impl FnOnce(&mut Config)) -> Self {
        let server = TestServer::start_with(|config| {
            local(config);
            change(config);
        })
        .await;
        let scene = Scene::on(server).await;
        let publisher = Publisher::start().await;
        install(&scene.alice, &publisher.publish(manifest))
            .await
            .ok();

        let mut alice = scene.alice.connect().await;
        let mut bob = scene.bob.connect().await;
        join(&mut alice, &scene.channel).await;
        alice.wait_for("voice_state_update").await;
        join(&mut bob, &scene.channel).await;
        bob.wait_for("voice_state_update").await;
        alice.drain().await;
        bob.drain().await;
        Self {
            scene,
            publisher,
            alice,
            bob,
        }
    }

    fn rooms_path(&self) -> String {
        format!("/api/channels/{}/games/dice/rooms", self.channel)
    }

    fn room_path(&self) -> String {
        format!("{}/r1", self.rooms_path())
    }

    /// Opens the room of the game.
    async fn open(&self, person: &Person) -> Answer {
        person.post(&self.rooms_path(), &json!({})).await
    }

    async fn act(&self, person: &Person, act: &Value) -> Answer {
        person.post(&self.room_path(), act).await
    }

    /// Lets the game ask the server for something, and returns what it hears.
    async fn ask(&self, method: &str, arguments: Value) -> Answer {
        let call = json!({ "type": "call", "method": method, "args": arguments });
        self.act(&self.scene.bob, &json!({ "act": "~h", "call": call }))
            .await
    }

    /// The rooms that are open in the channel.
    async fn rooms(&self) -> Value {
        let path = format!("/api/channels/{}/games", self.channel);
        self.scene.bob.get(&path).await.ok()["rooms"].clone()
    }
}

/// Says to have the room open.
async fn show(socket: &mut Socket, room: &str) {
    let game = json!({ "gameId": "dice", "roomId": room });
    status(socket, &json!({ "game": game })).await;
}

async fn install(admin: &Person, url: &str) -> Answer {
    admin
        .post("/api/admin/games", &json!({ "manifestUrl": url }))
        .await
}

/// The game as admins see it.
async fn installed(admin: &Person) -> Value {
    admin.get("/api/admin/games").await.ok()["games"][0].clone()
}

/// Waits for what happens after an answer.
#[track_caller]
fn until<Done: Future<Output = bool>>(check: impl Fn() -> Done) -> impl Future<Output = ()> {
    let caller = std::panic::Location::caller();
    async move {
        let come = async {
            while !check().await {
                sleep(Duration::from_millis(10)).await;
            }
        };
        assert!(
            timeout(Duration::from_secs(10), come).await.is_ok(),
            "it does not happen, at {caller}"
        );
    }
}
