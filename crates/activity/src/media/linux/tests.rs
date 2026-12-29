use std::{
    io::{BufRead, BufReader},
    process::{Child, Command, Stdio},
    sync::Arc,
};

use parking_lot::Mutex;
use rstest::rstest;
use tokio::sync::mpsc;
use zbus::{connection::Builder, interface, object_server::SignalContext};

use super::*;

fn value(value: impl Into<Value<'static>>) -> OwnedValue {
    value.into().try_into().expect("a value")
}

#[test]
fn a_player_tells_what_it_plays() {
    let metadata = HashMap::from([
        ("xesam:title".to_owned(), value(" Song ")),
        ("xesam:artist".to_owned(), value(vec!["One", "Two"])),
        ("xesam:album".to_owned(), value("Album")),
        (
            "xesam:url".to_owned(),
            value("https://open.spotify.com/track/abc?si=1"),
        ),
        (
            "mpris:artUrl".to_owned(),
            value("https://example.com/cover.png"),
        ),
        ("mpris:length".to_owned(), value(200_000_000_u64)),
    ]);

    let expected = Track {
        title: "Song".to_owned(),
        artist: "One, Two".to_owned(),
        album: "Album".to_owned(),
        cover: Some("https://example.com/cover.png".to_owned()),
        length: Some(200_000),
        position: Some(1500),
        player: "Spotify".to_owned(),
        address: Some("https://open.spotify.com/track/abc".to_owned()),
        is_video: false,
    };
    assert_eq!(
        track("spotify", &metadata, Some(&Value::I64(1_500_000))),
        Some(expected)
    );
}

#[test]
fn what_a_player_does_not_tell_well_is_left_out() {
    let metadata = HashMap::from([
        ("xesam:title".to_owned(), value("Song")),
        ("xesam:artist".to_owned(), value("Only One")),
        ("xesam:url".to_owned(), value("file:///home/alice/song.mp3")),
        ("mpris:artUrl".to_owned(), value("file:///tmp/cover.png")),
        ("mpris:length".to_owned(), value("long")),
    ]);

    let expected = Track {
        title: "Song".to_owned(),
        artist: "Only One".to_owned(),
        player: "Mpv".to_owned(),
        ..Track::default()
    };
    assert_eq!(track("mpv", &metadata, None), Some(expected));
    assert_eq!(track("mpv", &HashMap::new(), None), None, "no title");
}

#[rstest]
#[case("spotify", "Spotify")]
#[case("vlc.instance123", "VLC")]
#[case("netease-cloud-music", "网易云音乐")]
#[case("qqmusic", "QQ音乐")]
#[case("elisa", "Elisa")]
#[case("", "")]
fn players_have_the_names_people_know(#[case] player: &str, #[case] expected: &str) {
    assert_eq!(name_of(player), expected);
}

/// A bus of its own, so that the players of this computer are not looked at.
struct Bus {
    program: Child,
    address: String,
}

impl Bus {
    /// Nothing on a computer without a bus.
    fn start() -> Option<Self> {
        let mut program = Command::new("dbus-daemon")
            .args(["--session", "--nofork", "--print-address"])
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .ok()?;
        let mut address = String::new();
        BufReader::new(program.stdout.take()?)
            .read_line(&mut address)
            .ok()?;

        Some(Self {
            program,
            address: address.trim().to_owned(),
        })
    }

    async fn connect(&self) -> Connection {
        let builder = Builder::address(self.address.as_str()).expect("an address");
        builder.build().await.expect("a bus")
    }

    async fn player(&self, name: &str, title: &str) -> Fake {
        let state = State {
            is_playing: true,
            title: title.to_owned(),
        };
        let state = Arc::new(Mutex::new(state));
        let bus = self.connect().await;
        let player = Player(Arc::clone(&state));
        bus.object_server()
            .at(PATH, player)
            .await
            .expect("a player");
        bus.request_name(format!("{PREFIX}{name}"))
            .await
            .expect("a name");

        Fake { bus, state }
    }
}

impl Drop for Bus {
    fn drop(&mut self) {
        let _ = self.program.kill();
        let _ = self.program.wait();
    }
}

struct State {
    is_playing: bool,
    title: String,
}

struct Player(Arc<Mutex<State>>);

#[interface(name = "org.mpris.MediaPlayer2.Player")]
impl Player {
    #[zbus(property)]
    fn playback_status(&self) -> &str {
        if self.0.lock().is_playing {
            "Playing"
        } else {
            "Paused"
        }
    }

    #[zbus(property)]
    fn metadata(&self) -> HashMap<String, OwnedValue> {
        HashMap::from([("xesam:title".to_owned(), value(self.0.lock().title.clone()))])
    }
}

/// A player that does what a test wants.
struct Fake {
    bus: Connection,
    state: Arc<Mutex<State>>,
}

impl Fake {
    async fn set(&self, is_playing: bool, title: &str) {
        *self.state.lock() = State {
            is_playing,
            title: title.to_owned(),
        };
        let player = self
            .bus
            .object_server()
            .interface::<_, Player>(PATH)
            .await
            .expect("a player");
        let context: &SignalContext<'_> = player.signal_context();
        let player = player.get().await;
        player.playback_status_changed(context).await.expect("told");
        player.metadata_changed(context).await.expect("told");
    }
}

#[tokio::test]
async fn players_are_followed_as_they_come_play_and_go() {
    let Some(bus) = Bus::start() else {
        return;
    };
    let (tell, mut told) = mpsc::unbounded_channel();
    let ours = bus.connect().await;
    let following =
        tokio::spawn(async move { follow(&ours, &move |news| drop(tell.send(news))).await });
    let mut plays = async |expected: Option<&str>| {
        let is_it = |news: &News| match news {
            News::Plays(track) => Some(track.title.as_str()) == expected,
            _ => expected.is_none(),
        };
        let waited = timeout(Duration::from_secs(10), async {
            while !is_it(&told.recv().await.expect("a listener")) {}
        });
        waited.await.expect("in time");
    };

    plays(None).await;
    let player = bus.player("mock", "First").await;
    plays(Some("First")).await;
    player.set(true, "Second").await;
    plays(Some("Second")).await;
    player.set(false, "Second").await;
    plays(None).await;
    player.set(true, "Third").await;
    plays(Some("Third")).await;
    drop(player);
    plays(None).await;

    drop(bus);
    let ended = timeout(Duration::from_secs(10), following).await;
    assert!(ended.expect("in time").expect("no panic").is_err());
}
