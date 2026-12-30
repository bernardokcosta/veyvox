//! How players get into `veyvox-play`. The program itself has its own tests.

use futures_util::{SinkExt as _, StreamExt as _};
use serde_json::json;
use tokio::{
    io::{AsyncReadExt as _, AsyncWriteExt as _},
    net::TcpListener,
    sync::mpsc,
};
use tokio_tungstenite::{
    connect_async,
    tungstenite::{Error, Message},
};
use veyvox_domain::ids::UserId;
use veyvox_protocol::{
    games::Admission,
    play::{FromPlay, Simulation, ToPlay},
};
use veyvox_services::{Failure, games::RoomId, play::Program};

use crate::common::TestServer;

const ALICE: &str = "900000000000000001";
const BOB: &str = "900000000000000002";
const PORT: u16 = 7777;

/// A server whose game program is this test.
struct Scene {
    server: TestServer,
    orders: mpsc::Receiver<ToPlay>,
}

impl Scene {
    async fn new(host: Option<&str>) -> Self {
        let server = TestServer::start_with(|config| {
            "https://chat.example.com".clone_into(&mut config.settings.public_origin);
            config.settings.game_host = host.map(ToOwned::to_owned);
        })
        .await;
        let orders = start(&server, 0);
        Self { server, orders }
    }

    fn enter(&self, player: &str, room: &str) -> Admission {
        self.server
            .app
            .enter_arena(id(player), &key(room), false, || None)
            .unwrap()
    }

    fn told(&mut self) -> Vec<ToPlay> {
        std::iter::from_fn(|| self.orders.try_recv().ok()).collect()
    }

    /// The arena of the first room that was opened since the last look.
    fn opened(&mut self) -> u64 {
        self.told()
            .into_iter()
            .find_map(|order| match order {
                ToPlay::Open { arena, .. } => Some(arena),
                _ => None,
            })
            .unwrap()
    }
}

fn start(server: &TestServer, relay_port: u16) -> mpsc::Receiver<ToPlay> {
    let (link, orders) = mpsc::channel(16);
    server.app.play_started(Program {
        orders: link,
        port: PORT,
        relay_port,
        stun_port: Some(7778),
        certificate: "first".to_owned(),
    });
    orders
}

fn id(text: &str) -> UserId {
    text.parse().unwrap()
}

fn key(room: &str) -> RoomId {
    RoomId {
        channel_id: "900000000000000009".parse().unwrap(),
        game_id: "arena".to_owned(),
        room_id: room.to_owned(),
    }
}

fn is_admission(order: &ToPlay, player: &str, there: u64) -> bool {
    matches!(order, ToPlay::Admit { arena, player: who, .. } if *who == id(player) && *arena == there)
}

#[tokio::test]
async fn the_first_player_opens_the_room_with_its_rules() {
    let mut scene = Scene::new(None).await;
    let rules = Simulation {
        module: "rules.wasm".into(),
        setup: json!({ "map": "dust" }),
    };

    let admission = scene
        .server
        .app
        .enter_arena(id(ALICE), &key("one"), false, || Some(rules.clone()))
        .unwrap();
    scene.enter(BOB, "one");

    let told = scene.told();
    let ToPlay::Open { arena, simulation } = &told[0] else {
        panic!("{told:?}");
    };
    assert_eq!(simulation.as_ref(), Some(&rules));
    assert!(is_admission(&told[1], ALICE, *arena));
    assert!(is_admission(&told[2], BOB, *arena));
    assert_eq!(told.len(), 3);
    assert!(matches!(&told[1], ToPlay::Admit { ticket, .. } if *ticket == admission.ticket));
}

#[tokio::test]
async fn a_player_learns_where_to_connect() {
    let scene = Scene::new(None).await;

    let admission = scene.enter(ALICE, "one");

    assert_eq!(
        admission.url,
        format!("https://chat.example.com:7777/{}", admission.ticket)
    );
    assert_eq!(admission.certificate, "first");
    assert_eq!(admission.relay, "/api/play");
    assert!(admission.ticket.len() >= 32);
    assert_ne!(scene.enter(ALICE, "one").ticket, admission.ticket);
}

#[rstest::rstest]
#[case::another_host("games.example.com", "games.example.com:7777")]
#[case::another_port("games.example.com:9000", "games.example.com:9000")]
#[case::ipv6("[2001:db8::1]", "[2001:db8::1]:7777")]
#[case::ipv6_and_port("[2001:db8::1]:9000", "[2001:db8::1]:9000")]
#[tokio::test]
async fn the_operator_says_where_games_are(#[case] host: &str, #[case] expected: &str) {
    let scene = Scene::new(Some(host)).await;

    let admission = scene.enter(ALICE, "one");

    assert!(
        admission.url.starts_with(&format!("https://{expected}/")),
        "{}",
        admission.url
    );
}

#[tokio::test]
async fn only_a_game_that_may_connect_players_tells_them_how() {
    let scene = Scene::new(Some("games.example.com:9000")).await;
    let enter = |is_direct| {
        let app = &scene.server.app;
        app.enter_arena(id(ALICE), &key("one"), is_direct, || None)
            .unwrap()
    };

    assert_eq!(enter(false).stun, None);
    assert_eq!(enter(true).stun.unwrap(), "stun:games.example.com:7778");
}

#[tokio::test]
async fn somebody_plays_in_one_room_at_a_time() {
    let mut scene = Scene::new(None).await;
    scene.enter(ALICE, "one");
    let first = scene.opened();

    scene.enter(ALICE, "two");

    let told = scene.told();
    assert!(told.contains(&ToPlay::Remove {
        arena: first,
        player: id(ALICE)
    }));
}

#[tokio::test]
async fn whoever_leaves_is_taken_out_once() {
    let mut scene = Scene::new(None).await;
    scene.enter(ALICE, "one");
    let arena = scene.opened();

    scene.server.app.leave_arena(id(ALICE));
    scene.server.app.leave_arena(id(ALICE));

    let player = id(ALICE);
    assert_eq!(scene.told(), [ToPlay::Remove { arena, player }]);
}

#[tokio::test]
async fn a_room_that_is_over_is_another_one_next_time() {
    let mut scene = Scene::new(None).await;
    scene.enter(ALICE, "one");
    let arena = scene.opened();

    scene.server.app.close_arena(&key("one"));
    assert_eq!(scene.told(), [ToPlay::Close { arena }]);

    scene.enter(ALICE, "one");
    assert_ne!(scene.opened(), arena);
}

#[tokio::test]
async fn what_a_game_says_before_anybody_plays_is_not_lost() {
    let mut scene = Scene::new(None).await;
    let app = &scene.server.app;
    let message = json!({ "map": "dust" });

    app.tell_arena(&key("one"), message.clone(), || None);
    app.enter_arena(id(ALICE), &key("one"), false, || None)
        .unwrap();

    let told = scene.told();
    let ToPlay::Open { arena, .. } = told[0] else {
        panic!("{told:?}");
    };
    assert_eq!(told[1], ToPlay::Tell { arena, message });
    assert!(is_admission(&told[2], ALICE, arena));
}

#[tokio::test]
async fn a_room_whose_rules_broke_opens_anew() {
    let mut scene = Scene::new(None).await;
    scene.enter(ALICE, "one");
    let arena = scene.opened();
    let failed = FromPlay::Failed {
        arena,
        reason: "unreachable".to_owned(),
    };

    scene.server.app.heard_from_play(failed.clone());
    scene.server.app.heard_from_play(failed);
    scene.enter(ALICE, "one");

    let told = scene.told();
    assert_eq!(told[0], ToPlay::Close { arena });
    assert!(matches!(told[1], ToPlay::Open { arena: new, .. } if new != arena));
}

#[tokio::test]
async fn a_new_certificate_goes_to_whoever_comes_next() {
    let scene = Scene::new(None).await;

    scene.server.app.heard_from_play(FromPlay::Certificate {
        certificate: "second".to_owned(),
    });

    assert_eq!(scene.enter(ALICE, "one").certificate, "second");
}

#[tokio::test]
async fn nobody_plays_while_the_program_does_not_run() {
    let mut scene = Scene::new(None).await;
    scene.enter(ALICE, "one");
    let arena = scene.opened();

    scene.server.app.play_stopped();
    let refused = scene
        .server
        .app
        .enter_arena(id(ALICE), &key("one"), false, || None)
        .unwrap_err();
    let answer = scene.server.person("carol").await.get("/api/play").await;

    assert!(
        matches!(refused, Failure::Refused(refusal) if refusal.code.as_str() == "game_channel_unavailable")
    );
    assert_ne!(answer.status, 200);

    // It is back and knows nothing of before.
    scene.orders = start(&scene.server, 0);
    scene.enter(ALICE, "one");
    assert_ne!(scene.opened(), arena);
}

#[tokio::test]
async fn a_player_without_udp_reaches_the_program_through_the_server() {
    let program = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let scene = Scene::new(None).await;
    let _orders = start(&scene.server, program.local_addr().unwrap().port());

    let address = format!("ws://{}/api/play", scene.server.address);
    let (mut player, _) = connect_async(address).await.unwrap();
    player.send(Message::text("ticket")).await.unwrap();
    player
        .send(Message::binary(vec![0, 1, 255, 7]))
        .await
        .unwrap();

    let (mut link, _) = program.accept().await.unwrap();
    let mut heard = [0; 18];
    link.read_exact(&mut heard).await.unwrap();
    assert_eq!(&heard, b"\x06\0\0\0ticket\x04\0\0\0\0\x01\xff\x07");

    // Two messages in one packet, the second one in two.
    link.write_all(b"\x02\0\0\0ab\x03\0\0\0c").await.unwrap();
    assert_eq!(player.next().await.unwrap().unwrap(), Message::binary("ab"));
    link.write_all(b"de").await.unwrap();
    assert_eq!(
        player.next().await.unwrap().unwrap(),
        Message::binary("cde")
    );

    drop(link);
    let end = player.next().await;
    assert!(matches!(
        end,
        None | Some(Ok(Message::Close(_)) | Err(Error::Protocol(_) | Error::Io(_)))
    ));
}
