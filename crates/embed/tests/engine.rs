//! The engine as the app has it: another process, with a game that tries everything it must
//! not do. Nothing is heard and nothing is on the screen.
//!
//! `VEYVOX_EMBED_PROGRAM` says where the program is, with everything of CEF beside it, see
//! `docs/systems/clients.md`.

#![expect(
    clippy::panic,
    clippy::unwrap_used,
    reason = "a test ends with the first thing that is wrong"
)]

use std::{
    path::PathBuf,
    process::Stdio,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

use axum::{Router, extract::State, http::header, response::Html, routing::get};
use tokio::{
    io::{AsyncWriteExt as _, BufReader},
    net::TcpListener,
    process::{Child, ChildStdin, ChildStdout, Command},
    time::timeout,
};
use veyvox_pages::engine::{
    Button, Cursor, Fact, GamePage, Held, Input, PageCanvas, PageId, PageNews, PageOrder,
    PageSource, Place, Spot, Wish,
};
use veyvox_video::{Shown, Size, Way};

const PATIENCE: Duration = Duration::from_secs(20);
const GAME: PageId = PageId(1);
const HERE: Spot = Spot { x: 50.0, y: 40.0 };

/// A server with a game and with something no game may ask for.
struct Site {
    address: String,
    secrets: Arc<AtomicUsize>,
}

async fn site() -> Site {
    let secrets = Arc::new(AtomicUsize::new(0));
    let secret = |State(secrets): State<Arc<AtomicUsize>>| async move {
        secrets.fetch_add(1, Ordering::Relaxed);
        "secret"
    };
    let frames = [
        (header::CONTENT_SECURITY_POLICY, "frame-ancestors 'self'"),
        (header::X_FRAME_OPTIONS, "SAMEORIGIN"),
    ];
    let page = move || async move { (frames, Html(include_str!("probe.html"))) };
    let module = || async {
        let kind = [
            (header::CONTENT_TYPE, "application/javascript"),
            (header::ACCESS_CONTROL_ALLOW_ORIGIN, "*"),
        ];
        let module = include_str!("../../server/src/http/game_pages/veyvox.js");
        (kind, module)
    };
    let data = || async { ([(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*")], "data") };
    let router = Router::new()
        .route("/api/games/probe/v/1/assets/index.html", get(page))
        .route("/api/games/probe/v/1/assets/veyvox.js", get(module))
        .route("/api/games/probe/v/1/assets/data.txt", get(data))
        .route("/api/secret", get(secret))
        .with_state(secrets.clone());
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async { axum::serve(listener, router).await });
    Site { address, secrets }
}

fn game(site: &Site) -> GamePage {
    serde_json::from_value(serde_json::json!({
        "server": site.address,
        "gameId": "probe",
        "version": "1",
        "roomId": "r1",
        "channelId": "9",
        "spaceId": "8",
        "title": "Probe",
        "user": { "id": "1", "username": "alice", "displayName": "Alice", "avatarUrl": null },
        "locale": "en",
        "reducedMotion": false,
        "audio": { "deafened": false, "sfxVolume": 1.0 },
        "obstacle": null,
        "visibility": "shown",
        "isInCall": true,
        "people": {},
        "stored": {},
    }))
    .unwrap()
}

const fn canvas(width: u32, height: u32, scale: f64, in_memory: bool) -> PageCanvas {
    PageCanvas {
        width,
        height,
        scale,
        rate: 60,
        screen: None,
        in_memory,
    }
}

struct Engine {
    child: Child,
    orders: Option<ChildStdin>,
    news: BufReader<ChildStdout>,
    heard: Vec<PageNews>,
    _folder: tempfile::TempDir,
}

impl Engine {
    fn start() -> Self {
        let program = PathBuf::from(std::env::var_os("VEYVOX_EMBED_PROGRAM").unwrap());
        let folder = tempfile::tempdir().unwrap();
        let mut child = Command::new(program)
            .arg(folder.path())
            .env("VEYVOX_EMBED_MUTE", "1")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .unwrap();
        Self {
            orders: child.stdin.take(),
            news: BufReader::new(child.stdout.take().unwrap()),
            child,
            heard: Vec::new(),
            _folder: folder,
        }
    }

    async fn tell(&mut self, order: PageOrder) {
        let orders = self.orders.as_mut().unwrap();
        veyvox_link::write(orders, &order).await.unwrap();
        orders.flush().await.unwrap();
    }

    async fn act(&mut self, input: Input) {
        self.tell(PageOrder::Input(GAME, input)).await;
    }

    /// Presses a button of the mouse and lets it go.
    async fn click(&mut self, button: Button) {
        self.act(Input::Move(HERE, Held::default())).await;
        for is_down in [true, false] {
            self.act(Input::Button {
                at: HERE,
                button,
                is_down,
                count: 1,
                held: Held::default(),
            })
            .await;
        }
    }

    /// Waits for something to be said, whenever that was.
    async fn hear<T>(&mut self, what: &str, find: impl Fn(&PageNews) -> Option<T>) -> T {
        let wait = async {
            loop {
                if let Some(at) = self.heard.iter().position(|news| find(news).is_some()) {
                    return find(&self.heard.remove(at)).unwrap();
                }
                let news = veyvox_link::read(&mut self.news).await.unwrap();
                self.heard.push(news.unwrap());
            }
        };
        match timeout(PATIENCE, wait).await.ok() {
            Some(found) => found,
            None => panic!("{what} is never said, but {:?}", self.heard),
        }
    }

    /// What the game says about something, for the first time or again.
    async fn report(&mut self, about: &str) -> String {
        self.hear(about, |news| match news {
            PageNews::Wish(GAME, Wish::Keep(key, value)) if key == about => value.clone(),
            _ => None,
        })
        .await
    }

    async fn place(&mut self) -> Place {
        self.hear("a place", |news| match news {
            PageNews::Placed(GAME, place) => place.clone(),
            _ => None,
        })
        .await
    }

    async fn end(mut self) {
        self.orders = None;
        let ended = timeout(Duration::from_secs(5), self.child.wait()).await;
        assert!(ended.unwrap().unwrap().success());
    }
}

/// An engine that shows the game.
async fn play(site: &Site, canvas: PageCanvas) -> Engine {
    let mut engine = Engine::start();
    let source = PageSource::Game(Box::new(game(site)));
    engine.tell(PageOrder::Open(GAME, source)).await;
    engine.tell(PageOrder::Draw(GAME, Some(canvas))).await;
    engine.act(Input::Focus(true)).await;
    engine
}

#[tokio::test]
#[ignore = "needs the engine"]
async fn a_game_gets_nowhere() {
    let site = site().await;
    let mut engine = play(&site, canvas(1280, 720, 1.0, true)).await;
    assert_eq!(engine.report("init").await, "probe alice");
    assert_eq!(engine.report("origin").await, "null");
    assert_eq!(engine.report("engine").await, "undefined");
    assert_eq!(engine.report("size").await, "1280x720x1");
    assert_eq!(engine.report("cookie").await, "SecurityError");
    assert_eq!(engine.report("disk").await, "SecurityError");
    // The other one if there is no camera at all.
    let camera = engine.report("camera").await;
    assert!(["SecurityError", "NotFoundError"].contains(&camera.as_str()));
    assert_eq!(engine.report("place").await, "refused 1");
    assert_eq!(engine.report("secret").await, "TypeError");
    assert_eq!(engine.report("elsewhere").await, "TypeError");
    assert_eq!(engine.report("asset").await, "data");
    assert_eq!(engine.report("window").await, "null");
    assert_eq!(engine.report("top").await, "SecurityError");
    assert_eq!(engine.report("alive").await, "yes");

    // It can leave its own page, and is only gone then.
    let fact = Fact::Locale("pt-BR".to_owned());
    engine.tell(PageOrder::Fact(GAME, fact)).await;
    tokio::time::sleep(Duration::from_secs(1)).await;
    assert_eq!(site.secrets.load(Ordering::Relaxed), 0);
    let is_led_out = |news: &PageNews| matches!(news, PageNews::Link(..));
    assert!(!engine.heard.iter().any(is_led_out));
    engine.end().await;
}

#[tokio::test]
#[ignore = "needs the engine"]
async fn a_game_is_seen_and_played() {
    let site = site().await;
    let mut engine = play(&site, canvas(1200, 900, 1.5, true)).await;
    assert_eq!(engine.report("size").await, "800x600x1.5");
    engine.report("alive").await;

    let place = engine.place().await;
    assert!(!place.is_on_card);
    assert_eq!((place.width, place.height), (1200, 900));
    let mut shown = Shown::open(&veyvox_video::Place {
        name: place.name,
        size: Size::new(place.width, place.height),
        way: Way::Memory,
    })
    .unwrap();
    let Shown::Memory(shown) = &mut shown else {
        panic!("another way");
    };
    // The first pictures can be from before the game was there.
    let wait = async {
        loop {
            let is_drawn = shown.take().is_some_and(|picture| {
                let is = |x: usize, y: usize, color| picture[4 * (y * 1200 + x)..][..3] == color;
                is(75, 75, [0, 0, 255]) && is(1000, 800, [255, 128, 0])
            });
            if is_drawn {
                return;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    };
    timeout(PATIENCE, wait).await.unwrap();

    engine.click(Button::Left).await;
    assert_eq!(engine.report("down").await, "50 40 0 1 true");
    let cursor =
        |news: &PageNews| (*news == PageNews::Cursor(GAME, Cursor::Crosshair)).then_some(());
    engine.hear("the cursor", cursor).await;

    // The mouse belongs to the game now.
    let grabbed = |is_grabbed| {
        move |news: &PageNews| (*news == PageNews::Grab(GAME, is_grabbed)).then_some(())
    };
    engine.hear("a grab", grabbed(true)).await;
    assert_eq!(engine.report("lock").await, "true");
    assert_eq!(engine.report("grab").await, "yes");
    engine.act(Input::Turn(Spot { x: -7.0, y: 3.0 })).await;
    assert_eq!(engine.report("turn").await, "-7 3 true");
    engine.act(Input::Release).await;
    assert_eq!(engine.report("lock").await, "false");

    let by = Spot { x: 0.0, y: 120.0 };
    engine
        .act(Input::Wheel {
            at: HERE,
            by,
            held: Held::default(),
        })
        .await;
    assert_eq!(engine.report("wheel").await, "0 120");

    let key = |code: &str, key: &str, text: Option<&str>, is_down, held| Input::Key {
        code: code.to_owned(),
        key: key.to_owned(),
        text: text.map(str::to_owned),
        is_down,
        is_repeat: false,
        held,
    };
    engine
        .act(key("KeyW", "W", Some("W"), true, Held::SHIFT))
        .await;
    assert_eq!(engine.report("keydown").await, "KeyW W 87 false shiftKey");
    engine
        .act(key("KeyW", "w", None, false, Held::default()))
        .await;
    assert_eq!(engine.report("keyup").await, "KeyW w 87 false ");
    engine
        .act(key("ArrowUp", "ArrowUp", None, true, Held::default()))
        .await;
    assert_eq!(engine.report("keydown").await, "ArrowUp ArrowUp 38 false ");

    engine.click(Button::Right).await;
    assert_eq!(engine.report("full").await, "yes");
    let is_full = |news: &PageNews| (*news == PageNews::FullScreen(GAME, true)).then_some(());
    engine.hear("full screen", is_full).await;
    engine.act(Input::Shrink).await;
    let is_small = |news: &PageNews| (*news == PageNews::FullScreen(GAME, false)).then_some(());
    engine.hear("less than the screen", is_small).await;

    engine
        .tell(PageOrder::Draw(GAME, Some(canvas(640, 480, 1.0, true))))
        .await;
    let place = engine.place().await;
    assert_eq!((place.width, place.height), (640, 480));
    engine.end().await;
}

#[tokio::test]
#[ignore = "needs the engine"]
async fn somebody_writes_in_a_page() {
    let site = site().await;
    let mut engine = play(&site, canvas(800, 600, 1.0, true)).await;
    engine.report("alive").await;
    let at = Spot { x: 50.0, y: 210.0 };
    for is_down in [true, false] {
        engine
            .act(Input::Button {
                at,
                button: Button::Left,
                is_down,
                count: 1,
                held: Held::default(),
            })
            .await;
    }
    for letter in ["h", "é"] {
        engine
            .act(Input::Key {
                code: "KeyH".to_owned(),
                key: letter.to_owned(),
                text: Some(letter.to_owned()),
                is_down: true,
                is_repeat: false,
                held: Held::default(),
            })
            .await;
    }
    assert_eq!(engine.report("text").await, "h");
    assert_eq!(engine.report("text").await, "hé");
    engine.act(Input::Write("日本語".to_owned())).await;
    assert_eq!(engine.report("text").await, "hé日本語");
    engine.end().await;
}

#[tokio::test]
#[ignore = "needs the engine"]
async fn a_page_that_is_put_away_goes_on() {
    let site = site().await;
    let mut engine = play(&site, canvas(800, 600, 1.0, cfg!(not(windows)))).await;
    engine.report("alive").await;
    assert_eq!(engine.place().await.is_on_card, cfg!(windows));
    engine.tell(PageOrder::Draw(GAME, None)).await;
    engine.act(Input::Focus(false)).await;
    engine.act(Input::Focus(true)).await;
    // It still answers.
    let page = canvas(400, 300, 1.0, cfg!(not(windows)));
    engine.tell(PageOrder::Draw(GAME, Some(page))).await;
    let place = engine.place().await;
    assert_eq!((place.width, place.height), (400, 300));
    engine.tell(PageOrder::Close(GAME)).await;
    engine.end().await;
}
