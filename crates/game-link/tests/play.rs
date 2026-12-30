//! Two people play through a real `veyvox-play`.

#![expect(
    clippy::panic,
    clippy::unwrap_used,
    reason = "a test ends with the first thing that is wrong"
)]

use std::{collections::BTreeMap, net::Ipv4Addr, time::Duration};

use axum::{
    Router,
    extract::ws::{Message, WebSocket, WebSocketUpgrade},
    routing::any,
};
use serde_json::{Value, json};
use tokio::{
    io::{AsyncReadExt as _, AsyncWriteExt as _, DuplexStream, duplex},
    net::{TcpListener, TcpStream},
    sync::mpsc,
    time::timeout,
};
use veyvox_client::link::http_client;
use veyvox_game_link::{Told, Wanted, play};
use veyvox_pages::{
    bridge::{Game, Speaker, ToPage},
    engine::{GamePage, Wish},
    realtime::{NoAdmission, Person},
};
use veyvox_protocol::{
    games::Admission,
    play::{Arena, FromPlay, ToPlay},
};

const PATIENCE: Duration = Duration::from_secs(20);

/// The program that carries games, as the server starts it.
struct Arenas {
    orders: DuplexStream,
    news: DuplexStream,
    port: u16,
    relay_port: u16,
    certificate: String,
}

impl Arenas {
    async fn start() -> Self {
        let (mut orders, theirs) = duplex(64 * 1024);
        let (mut news, ours) = duplex(64 * 1024);
        let config = veyvox_play::Config {
            port: 0,
            stun_port: 0,
            address: Some(Ipv4Addr::LOCALHOST.into()),
        };
        tokio::spawn(veyvox_play::run(config, theirs, ours));
        let started = veyvox_link::read(&mut news).await.unwrap();
        let Some(FromPlay::Started {
            port,
            relay_port,
            certificate,
            ..
        }) = started
        else {
            panic!("it did not start");
        };
        let arena: Arena = serde_json::from_value(json!(1)).unwrap();
        let open = ToPlay::Open {
            arena,
            simulation: None,
        };
        veyvox_link::write(&mut orders, &open).await.unwrap();
        Self {
            orders,
            news,
            port,
            relay_port,
            certificate,
        }
    }

    async fn admit(&mut self, player: u64) -> Admission {
        let ticket = format!("ticket-{player}");
        let admit = ToPlay::Admit {
            arena: serde_json::from_value(json!(1)).unwrap(),
            ticket: ticket.clone(),
            player: player.to_string().parse().unwrap(),
        };
        veyvox_link::write(&mut self.orders, &admit).await.unwrap();
        // An order takes a moment to arrive.
        tokio::time::sleep(Duration::from_millis(50)).await;
        Admission {
            url: format!("https://127.0.0.1:{}/{ticket}", self.port),
            certificate: self.certificate.clone(),
            relay: "/play".to_owned(),
            ticket,
            stun: None,
        }
    }
}

fn page(server: &str, player: u64) -> GamePage {
    let names = [(1, "Alice"), (2, "Bob")];
    let people: BTreeMap<_, _> = names
        .iter()
        .map(|(id, name)| {
            let person = Person {
                display_name: (*name).to_owned(),
                avatar_url: None,
            };
            (id.to_string(), person)
        })
        .collect();
    serde_json::from_value(json!({
        "server": server,
        "gameId": "juno",
        "version": "1.0.0",
        "roomId": "r1",
        "channelId": "10",
        "spaceId": "11",
        "title": "Juno",
        "user": {
            "id": player.to_string(),
            "username": "somebody",
            "displayName": "Somebody",
            "avatarUrl": null,
        },
        "locale": "en",
        "reducedMotion": false,
        "capabilities": {},
        "features": { "realtime": 1 },
        "audio": { "deafened": false, "sfxVolume": 1.0 },
        "obstacle": null,
        "visibility": "shown",
        "isInCall": true,
        "people": people,
        "stored": {},
    }))
    .unwrap()
}

/// Somebody who plays, and what their game hears.
struct Player {
    told: mpsc::Sender<Told>,
    wanted: mpsc::UnboundedReceiver<Wanted>,
}

impl Player {
    fn join(server: &str, player: u64) -> Self {
        let (told, orders) = mpsc::channel(64);
        let (want, wanted) = mpsc::unbounded_channel();
        let game = Game::new(page(server, player), false);
        let origin = server.parse().unwrap();
        let http = http_client().unwrap();
        tokio::spawn(play(game, origin, http, orders, move |it| {
            let _ = want.send(it);
        }));
        Self { told, wanted }
    }

    async fn say(&self, message: Value, bytes: Option<Vec<u8>>) {
        let said = Told::Said(Speaker::Game, message.to_string(), bytes);
        self.told.send(said).await.unwrap();
    }

    async fn next(&mut self) -> Wanted {
        timeout(PATIENCE, self.wanted.recv())
            .await
            .unwrap()
            .unwrap()
    }

    async fn is_asked_to_be_let_in(&mut self) {
        while !matches!(self.next().await, Wanted::Wish(Wish::Admit)) {}
    }

    /// The next message of this type, with its bytes.
    async fn hears(&mut self, kind: &str) -> (Value, Option<Vec<u8>>) {
        loop {
            if let Wanted::Page(message @ (ToPage::Tell { .. } | ToPage::Pass { .. })) =
                self.next().await
            {
                let (json, bytes) = message.write();
                let mut json: Value = serde_json::from_str(&json).unwrap();
                if json["message"]["type"] == kind {
                    return (json["message"].take(), bytes);
                }
            }
        }
    }

    async fn is_connected(&mut self) {
        while self.hears("host:realtime_state").await.0["state"] != "open" {}
    }

    async fn open(&self) {
        let open = json!({ "type": "game:realtime_open", "requestId": "1" });
        self.say(open, None).await;
    }

    async fn sees_others(&mut self, count: usize) {
        loop {
            let (peers, _) = self.hears("host:realtime_peers").await;
            let is_there = |it: &&Value| it["connected"] == true;
            if peers["peers"]
                .as_array()
                .unwrap()
                .iter()
                .filter(is_there)
                .count()
                == count
            {
                return;
            }
        }
    }
}

async fn write_frame(sink: &mut (impl tokio::io::AsyncWrite + Unpin), frame: &[u8]) {
    let length = u32::try_from(frame.len()).unwrap();
    sink.write_all(&length.to_le_bytes()).await.unwrap();
    sink.write_all(frame).await.unwrap();
}

/// What the server does for a network without UDP.
async fn relay(mut socket: WebSocket, port: u16) {
    let mut stream = TcpStream::connect((Ipv4Addr::LOCALHOST, port))
        .await
        .unwrap();
    let Some(Ok(Message::Text(ticket))) = socket.recv().await else {
        return;
    };
    write_frame(&mut stream, ticket.as_bytes()).await;
    let (mut source, mut sink) = stream.into_split();
    let (frames, mut arrived) = mpsc::channel(16);
    tokio::spawn(async move {
        while let Ok(length) = source.read_u32_le().await {
            let mut frame = vec![0; length as usize];
            source.read_exact(&mut frame).await.unwrap();
            if frames.send(frame).await.is_err() {
                return;
            }
        }
    });
    loop {
        tokio::select! {
            Some(frame) = arrived.recv() => {
                socket.send(Message::Binary(frame.into())).await.unwrap();
            }
            message = socket.recv() => match message {
                Some(Ok(Message::Binary(frame))) => write_frame(&mut sink, &frame).await,
                _ => return,
            }
        }
    }
}

async fn serve(relay_port: u16) -> String {
    let route = any(move |upgrade: WebSocketUpgrade| async move {
        upgrade.on_upgrade(move |socket| relay(socket, relay_port))
    });
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, Router::new().route("/play", route))
            .await
            .unwrap();
    });
    format!("http://{address}")
}

#[tokio::test(flavor = "multi_thread")]
async fn two_people_hear_each_other_on_both_ways() {
    let mut arenas = Arenas::start().await;
    let server = serve(arenas.relay_port).await;
    let (mut alice, mut bob) = (Player::join(&server, 1), Player::join(&server, 2));

    alice.open().await;
    alice.is_asked_to_be_let_in().await;
    let admission = arenas.admit(1).await;
    alice
        .told
        .send(Told::Admitted(Ok(admission)))
        .await
        .unwrap();
    alice.is_connected().await;

    // Nobody takes QUIC for this one, so the server hands everything on.
    bob.open().await;
    let nobody = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
    let nobody = format!("https://{}/x", nobody.local_addr().unwrap());
    loop {
        match bob.next().await {
            Wanted::Wish(Wish::Admit) => {
                let mut admission = arenas.admit(2).await;
                admission.url.clone_from(&nobody);
                let admitted = Told::Admitted(Ok(admission));
                bob.told.send(admitted).await.unwrap();
            }
            Wanted::Page(message) if message.clone().write().0.contains("\"state\":\"open\"") => {
                break;
            }
            _ => {}
        }
    }
    alice.sees_others(1).await;

    for way in ["fast", "reliable"] {
        let hello = json!({ "type": "game:realtime_send", "to": "all", "channel": way });
        alice.say(hello.clone(), Some(vec![1, 2, 3])).await;
        let (heard, bytes) = bob.hears("host:realtime_message").await;
        assert_eq!(
            (heard["from"].as_str(), heard["channel"].as_str()),
            (Some("1"), Some(way))
        );
        assert_eq!(bytes, Some(vec![1, 2, 3]));

        let mut answer = hello;
        answer["data"] = "hi".into();
        bob.say(answer, None).await;
        let (heard, bytes) = alice.hears("host:realtime_message").await;
        assert_eq!(heard["data"], "hi");
        assert_eq!(bytes, None);
    }
    drop(arenas.news);
}

#[tokio::test(flavor = "multi_thread")]
async fn whoever_goes_is_seen_to_go() {
    let mut arenas = Arenas::start().await;
    let server = serve(arenas.relay_port).await;
    let mut players = Vec::new();
    for id in [1, 2] {
        let mut player = Player::join(&server, id);
        player.open().await;
        player.is_asked_to_be_let_in().await;
        let admission = arenas.admit(id).await;
        player
            .told
            .send(Told::Admitted(Ok(admission)))
            .await
            .unwrap();
        player.is_connected().await;
        players.push(player);
    }
    let mut alice = players.remove(0);
    alice.sees_others(1).await;

    // The page is closed: nobody can tell the game anything any more.
    drop(players);
    alice.sees_others(0).await;
}

#[tokio::test]
async fn a_game_without_admission_hears_that_it_is_closed() {
    let mut alice = Player::join("http://127.0.0.1:1", 1);
    alice.open().await;
    alice.is_asked_to_be_let_in().await;
    let no = Told::Admitted(Err(NoAdmission::NotPermitted));
    alice.told.send(no).await.unwrap();
    while alice.hears("host:realtime_state").await.0["state"] != "closed" {}
}
