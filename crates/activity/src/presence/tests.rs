use std::sync::atomic::{AtomicU32, Ordering};

use serde_json::json;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    time::{Instant, timeout},
};

use super::{
    frame::{Kind, written},
    *,
};

/// Places no program knows, so that nothing real is listened to.
struct Lab {
    places: Vec<Place>,
    #[cfg(unix)]
    _folder: tempfile::TempDir,
}

impl Lab {
    #[cfg(windows)]
    fn new() -> Self {
        static LAST: AtomicU32 = AtomicU32::new(0);
        let number = LAST.fetch_add(1, Ordering::Relaxed);
        let name = format!("veyvox-test-{}-{number}", std::process::id());

        Self {
            places: system::places(&name),
        }
    }

    #[cfg(unix)]
    fn new() -> Self {
        static LAST: AtomicU32 = AtomicU32::new(0);
        let number = LAST.fetch_add(1, Ordering::Relaxed);
        let folder = tempfile::tempdir().expect("a folder");
        let name = |at| folder.path().join(format!("test-{number}-{at}"));

        Self {
            places: (0..NAMES).map(name).collect(),
            _folder: folder,
        }
    }

    fn start(&self) -> (Server, watch::Receiver<Option<Push>>) {
        let (sender, shown) = watch::channel(None);
        (
            Server::start(&Handle::current(), self.places.clone(), sender),
            shown,
        )
    }

    /// Connects like a game, as soon as somebody listens.
    async fn connect(&self, at: usize) -> impl AsyncRead + AsyncWrite + Unpin + use<> {
        for _ in 0..200 {
            #[cfg(windows)]
            let stream =
                tokio::net::windows::named_pipe::ClientOptions::new().open(&self.places[at]);
            #[cfg(unix)]
            let stream = tokio::net::UnixStream::connect(&self.places[at]).await;
            if let Ok(stream) = stream {
                return stream;
            }
            sleep(Duration::from_millis(10)).await;
        }
        panic!("nobody listens");
    }

    async fn play(&self, at: usize, name: &str) -> impl AsyncRead + AsyncWrite + Unpin + use<> {
        let mut game = self.connect(at).await;
        let activity = json!({"cmd": "SET_ACTIVITY", "args": {"activity": {"name": name}}});
        let hello = written(Kind::Hello, &json!({"client_id": "1"}));
        let both = [hello, written(Kind::Command, &activity)].concat();
        game.write_all(&both).await.expect("sent");
        game
    }
}

/// Waits until a game with this name is shown, or none.
async fn shows(shown: &mut watch::Receiver<Option<Push>>, name: Option<&str>) {
    let is_it =
        |push: &Option<Push>| push.as_ref().and_then(|push| push.told.name.as_deref()) == name;
    let waited = timeout(Duration::from_secs(10), shown.wait_for(is_it)).await;
    drop(waited.expect("in time").expect("a server"));
}

#[tokio::test]
async fn the_last_game_is_shown_and_the_first_again_when_it_ends() {
    let lab = Lab::new();
    let (_server, mut shown) = lab.start();

    let first = lab.play(0, "First").await;
    shows(&mut shown, Some("First")).await;
    let second = lab.play(9, "Second").await;
    shows(&mut shown, Some("Second")).await;

    drop(second);
    let start = Instant::now();
    shows(&mut shown, Some("First")).await;
    assert!(start.elapsed() > GRACE / 2, "it could have come back");
    drop(first);
    shows(&mut shown, None).await;
}

#[tokio::test]
async fn names_of_another_program_are_left_to_it() {
    let lab = Lab::new();
    let (_other, mut others) = lab.start();
    let _game = lab.play(3, "Game").await;
    shows(&mut others, Some("Game")).await;

    let (_ours, ours) = lab.start();
    sleep(Duration::from_millis(100)).await;
    let _second = lab.play(3, "Second").await;
    shows(&mut others, Some("Second")).await;
    assert!(ours.borrow().is_none());
}

#[tokio::test]
async fn listening_can_begin_again() {
    let lab = Lab::new();
    let (server, mut shown) = lab.start();
    let mut game = lab.play(0, "Game").await;
    shows(&mut shown, Some("Game")).await;

    drop(server);
    let mut rest = Vec::new();
    let _ = timeout(Duration::from_secs(5), game.read_to_end(&mut rest))
        .await
        .expect("closed");
    let (_server, mut shown) = lab.start();
    let _game = lab.play(0, "Again").await;
    shows(&mut shown, Some("Again")).await;
}

#[tokio::test]
async fn too_many_programs_are_sent_away() {
    let lab = Lab::new();
    let (_server, mut shown) = lab.start();
    let mut games = Vec::new();
    for number in 0..MOST_PROGRAMS {
        let name = number.to_string();
        games.push(lab.play(0, &name).await);
        shows(&mut shown, Some(&name)).await;
    }

    let mut one_more = lab.connect(0).await;
    let mut byte = [0];
    let read = timeout(Duration::from_secs(5), one_more.read(&mut byte)).await;
    assert!(matches!(read.expect("no waiting"), Ok(0) | Err(_)));
}
