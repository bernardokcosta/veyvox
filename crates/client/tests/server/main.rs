//! The client against a real server.
#![expect(clippy::unwrap_used, reason = "a test that cannot go on has failed")]

mod account;
mod commands;
mod files;
mod reports;
mod stickers;

use std::{net::SocketAddr, time::Duration};

use rstest::rstest;
use tempfile::TempDir;
use tokio::{
    io::copy_bidirectional,
    net::{TcpListener, TcpStream},
    sync::watch,
    time::timeout,
};
use veyvox::{Server, config::Config, router};
use veyvox_client::{
    Origin, Token,
    api::{Api, Failure},
    connection::Notice,
    link::{Link, http_client},
    session::{Session, Update},
    world::World,
};
use veyvox_protocol::{
    ClientEvent, ErrorCode, LoginRequest, PROTOCOL, RegisterRequest, ServerEvent, Status, Terms,
    VEYVOX_TERMS,
};
use veyvox_services::{App, Settings};
use veyvox_store::{Options, Store};

const PATIENCE: Duration = Duration::from_secs(10);
const PASSWORD: &str = "correct horse";

/// A whole server on a port of its own.
struct Host {
    api: Api,
    address: SocketAddr,
    _directory: TempDir,
}

impl Host {
    async fn start() -> Self {
        let directory = TempDir::new().unwrap();
        let at = |name: &str| Some(directory.path().join(name).display().to_string());
        let mut config = Config::from_env(|name| match name {
            "JWT_SECRET" => Some("0123456789abcdef0123456789abcdef".to_owned()),
            "DB_PATH" => at("veyvox.db"),
            "VEYVOX_WEB_DIR" => at("web"),
            "UPLOAD_DIR" => at("uploads"),
            _ => None,
        })
        .unwrap();
        config.settings = Settings {
            password_cost: 4,
            ..config.settings
        };
        config.disable_rate_limits = true;
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        // Stickers are written with it.
        config.settings.public_origin = format!("http://{address}");

        let store = Store::open(&config.database, &Options::default()).unwrap();
        let app = App::open(store, config.settings.clone()).await.unwrap();
        let service =
            router(Server::new(app, config)).into_make_service_with_connect_info::<SocketAddr>();
        tokio::spawn(async move { axum::serve(listener, service).await });
        let api = Api::new(http_client().unwrap(), address.to_string().parse().unwrap());
        Self {
            api,
            address,
            _directory: directory,
        }
    }

    async fn sign_up(&self, name: &str) -> Token {
        let request = RegisterRequest {
            username: name.to_owned(),
            password: PASSWORD.to_owned(),
            display_name: None,
            avatar_color: None,
            invite_token: None,
            accepted_terms: Terms {
                veyvox: VEYVOX_TERMS,
                server: 0,
            },
        };
        Token::new(self.api.register(&request).await.unwrap().token)
    }

    fn connect(&self, token: &Token) -> Link {
        let http = http_client().unwrap();
        Link::open(http, self.api.origin().clone(), token)
    }
}

/// A network between a client and the server that can break.
struct Cable {
    origin: Origin,
    ends: watch::Sender<()>,
}

impl Cable {
    async fn to(server: SocketAddr) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let (ends, cut) = watch::channel(());
        tokio::spawn(async move {
            while let Ok((mut near, _)) = listener.accept().await {
                let mut cut = cut.clone();
                cut.mark_unchanged();
                tokio::spawn(async move {
                    let mut far = TcpStream::connect(server).await.unwrap();
                    tokio::select! {
                        _ = copy_bidirectional(&mut near, &mut far) => {}
                        _ = cut.changed() => {}
                    }
                });
            }
        });
        Self {
            origin: address.to_string().parse().unwrap(),
            ends,
        }
    }

    /// Breaks every connection there is. New ones work.
    fn cut(&self) {
        self.ends.send_replace(());
    }
}

async fn next(link: &mut Link) -> Notice {
    timeout(PATIENCE, link.next()).await.unwrap().unwrap()
}

async fn enter(link: &mut Link) -> World {
    loop {
        if let Notice::Event(event) = next(link).await
            && let ServerEvent::Ready(ready) = *event
        {
            return World::new(*ready, 0);
        }
    }
}

#[tokio::test]
async fn whoever_signs_in_sees_themselves_online() {
    let host = Host::start().await;
    let info = host.api.instance_info().await.unwrap();
    assert_eq!(info.protocol, PROTOCOL);
    host.sign_up("alice").await;

    let request = LoginRequest {
        username: "alice".to_owned(),
        password: PASSWORD.to_owned(),
    };
    let session = host.api.login(&request).await.unwrap();
    let mut link = host.connect(&Token::new(session.token));
    let world = enter(&mut link).await;

    assert_eq!(world.me().id, session.user.id);
    assert_eq!(world.me().status, Status::Online);
}

#[rstest]
#[case("alice", "wrong password")]
#[case("nobody", PASSWORD)]
#[tokio::test]
async fn a_wrong_name_or_password_is_refused(#[case] name: &str, #[case] password: &str) {
    let host = Host::start().await;
    host.sign_up("alice").await;

    let refused = host
        .api
        .login(&LoginRequest {
            username: name.to_owned(),
            password: password.to_owned(),
        })
        .await
        .unwrap_err();

    assert_eq!(refused.code(), Some(ErrorCode::InvalidCredentials));
}

#[tokio::test]
async fn a_session_that_is_worth_nothing_is_told_and_found_out() {
    let host = Host::start().await;
    let forged = Token::new("not.a.token".to_owned());

    let mut link = host.connect(&forged);
    assert!(matches!(next(&mut link).await, Notice::Refused));

    let failure = host.api.signed_in(forged).me().await.unwrap_err();
    assert!(failure.ends_session());
}

#[tokio::test]
async fn nobody_there_is_no_reason_to_sign_out() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    drop(listener);
    let api = Api::new(http_client().unwrap(), address.to_string().parse().unwrap());

    let failure = api.me().await.unwrap_err();

    assert_eq!(failure, Failure::Unreachable);
    assert!(!failure.ends_session());
}

#[tokio::test]
async fn what_one_device_says_arrives_at_the_other() {
    let host = Host::start().await;
    let token = host.sign_up("alice").await;
    let mut phone = host.connect(&token);
    enter(&mut phone).await;
    let mut computer = host.connect(&token);
    let mut world = enter(&mut computer).await;

    let status = ClientEvent::PresenceUpdate {
        status: Status::Dnd,
    };
    assert!(phone.speaker().say(status));

    while world.me().status != Status::Dnd {
        if let Notice::Event(event) = next(&mut computer).await {
            world.apply(*event);
        }
    }
}

#[tokio::test]
async fn after_a_break_it_hears_what_it_missed() {
    let host = Host::start().await;
    let token = host.sign_up("alice").await;
    let cable = Cable::to(host.address).await;
    let mut phone = Link::open(http_client().unwrap(), cable.origin.clone(), &token);
    let mut world = enter(&mut phone).await;
    let mut computer = host.connect(&token);
    enter(&mut computer).await;

    cable.cut();
    while !matches!(next(&mut phone).await, Notice::Online(false)) {}
    let status = ClientEvent::PresenceUpdate {
        status: Status::Idle,
    };
    assert!(computer.speaker().say(status));

    let mut has_resumed = false;
    while world.me().status != Status::Idle {
        if let Notice::Event(event) = next(&mut phone).await {
            assert!(!matches!(*event, ServerEvent::Ready(_)), "it started over");
            has_resumed |= matches!(*event, ServerEvent::Resumed);
            world.apply(*event);
        }
    }
    assert!(has_resumed);
}

/// Follows a session from its start until its world is as `is_done` wants it.
async fn follow(session: &mut Session, is_done: impl Fn(&World) -> bool) -> World {
    follow_from(None, session, is_done).await
}

/// Goes on with the world that [`follow`] returned.
async fn follow_from(
    mut world: Option<World>,
    session: &mut Session,
    is_done: impl Fn(&World) -> bool,
) -> World {
    loop {
        let update = timeout(PATIENCE, session.next()).await.unwrap().unwrap();
        let needs = update.apply(&mut world, 0);
        session.ask(needs);
        if let Some(world) = world.take_if(|world| is_done(world)) {
            return world;
        }
    }
}

#[tokio::test]
async fn a_space_that_somebody_makes_appears_with_its_channels() {
    let host = Host::start().await;
    let token = host.sign_up("alice").await;
    let mut session = Session::start(http_client().unwrap(), &host.api, token.clone());
    follow(&mut session, |_| true).await;

    let made = http_client()
        .unwrap()
        .post(host.api.origin().at("/api/spaces"))
        .bearer_auth(token.reveal())
        .json(&serde_json::json!({ "name": "Team" }))
        .send()
        .await
        .unwrap();
    assert_eq!(made.status(), 201);

    let mut session = Session::start(http_client().unwrap(), &host.api, token);
    let world = follow(&mut session, |world| world.spaces().next().is_some()).await;
    let space = world.spaces().next().unwrap();
    assert_eq!(space.space.name, "Team");
    assert!(space.sections().iter().any(|it| !it.channels.is_empty()));
    assert!(space.members.contains_key(&world.me().id));
}

#[tokio::test]
async fn a_session_ends_when_its_token_is_worth_nothing() {
    let host = Host::start().await;
    let forged = Token::new("not.a.token".to_owned());
    let mut session = Session::start(http_client().unwrap(), &host.api, forged);

    while !matches!(
        timeout(PATIENCE, session.next()).await.unwrap(),
        Some(Update::SignedOut)
    ) {}

    assert!(session.next().await.is_none());
}
