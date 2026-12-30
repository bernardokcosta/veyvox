//! Films from a server, played without speakers and without a window.

use std::time::Duration;

use axum::{
    Router,
    body::Body,
    extract::{Path, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse as _, Response},
    routing::get,
};
use futures_util::{StreamExt as _, stream};
use tokio::{
    net::TcpListener,
    sync::mpsc,
    time::{sleep, timeout},
};
use veyvox_call::{
    engine::Place,
    player::{FilmCanvas, FilmFacts, FilmMoment, FilmState},
};

use super::*;

const FILM: FilmId = FilmId(1);
const CANVAS: FilmCanvas = FilmCanvas {
    longest: 48,
    in_memory: true,
};

/// What the server of these tests has.
macro_rules! film {
    ($name:literal) => {
        include_bytes!(concat!("../../../rtc/tests/films/", $name)).as_slice()
    };
}

/// How a server gives a file.
#[derive(Clone, Copy, PartialEq)]
enum Manner {
    FromAnyPlace,
    OnlyWhole,
    /// Every answer breaks off after so many bytes.
    BrokenAfter(usize),
}

/// An answer that breaks off.
fn broken(bytes: Vec<u8>) -> Body {
    let end = async {
        // What was said before has to arrive first.
        sleep(Duration::from_millis(50)).await;
        Err(std::io::Error::from(std::io::ErrorKind::ConnectionReset))
    };
    Body::from_stream(stream::iter([Ok(bytes)]).chain(stream::once(end)))
}

async fn film(
    State(manner): State<Manner>,
    Path(name): Path<String>,
    headers: HeaderMap,
) -> Response {
    let file = match name.as_str() {
        "av1.mp4" => film!("av1.mp4"),
        "hevc.mp4" => film!("hevc.mp4"),
        "song.mp3" => film!("song.mp3"),
        "vp9.webm" => film!("vp9.webm"),
        "text.mp4" => b"what somebody wrote",
        _ => return StatusCode::NOT_FOUND.into_response(),
    };
    let start = headers.get(header::RANGE).and_then(|range| {
        let range = range.to_str().ok()?.strip_prefix("bytes=")?;
        range.strip_suffix('-')?.parse::<usize>().ok()
    });
    let length = file.len();
    match start.filter(|_| manner != Manner::OnlyWhole) {
        Some(start) if start >= length => StatusCode::RANGE_NOT_SATISFIABLE.into_response(),
        Some(start) => Response::builder()
            .status(StatusCode::PARTIAL_CONTENT)
            .header(
                header::CONTENT_RANGE,
                format!("bytes {start}-{}/{length}", length - 1),
            )
            .body(match manner {
                Manner::BrokenAfter(count) if start + count < length => {
                    broken(file[start..start + count].to_vec())
                }
                _ => Body::from(&file[start..]),
            })
            .unwrap(),
        None => file.into_response(),
    }
}

struct Stage {
    player: Player,
    told: mpsc::Receiver<PlayerNews>,
    server: String,
}

impl Stage {
    async fn new(manner: Manner) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let server = format!("http://{}", listener.local_addr().unwrap());
        let router = Router::new().route("/{name}", get(film)).with_state(manner);
        tokio::spawn(async move { axum::serve(listener, router).await });
        let (tell, told) = mpsc::channel(4096);
        Self {
            player: Player::new(News::new(tell)).unwrap(),
            told,
            server,
        }
    }

    fn open(&mut self, name: &str) {
        let source = FilmSource::Server(format!("{}/{name}", self.server));
        self.player.order(PlayerOrder::Open(FILM, source));
    }

    async fn next(&mut self) -> PlayerNews {
        let news = timeout(Duration::from_secs(10), self.told.recv()).await;
        news.unwrap().unwrap()
    }

    async fn facts(&mut self) -> FilmFacts {
        loop {
            if let PlayerNews::Opened(FILM, facts) = self.next().await {
                return facts;
            }
        }
    }

    async fn place(&mut self) -> Place {
        loop {
            if let PlayerNews::Placed(FILM, Some(place)) = self.next().await {
                return place;
            }
        }
    }

    async fn moment(&mut self, is_it: impl Fn(FilmMoment) -> bool) -> FilmMoment {
        loop {
            match self.next().await {
                PlayerNews::Now(FILM, moment) if is_it(moment) => return moment,
                PlayerNews::Failed(_) => panic!("it failed"),
                _ => {}
            }
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_film_without_sound_is_played_to_its_end() {
    let mut stage = Stage::new(Manner::FromAnyPlace).await;
    stage.open("av1.mp4");
    let facts = stage.facts().await;
    assert_eq!((facts.size, facts.has_sound), (Some((96, 54)), false));

    // What it begins with is seen before it plays.
    stage.player.order(PlayerOrder::Draw(FILM, Some(CANVAS)));
    let place = stage.place().await;
    assert_eq!((place.width, place.height), (48, 26));

    let start = std::time::Instant::now();
    stage.player.order(PlayerOrder::Play(FILM));
    let over = stage.moment(|it| it.state == FilmState::Over).await;
    assert!((1_900..=2_100).contains(&over.at_ms), "{}", over.at_ms);
    assert!((1_800..=4_000).contains(&start.elapsed().as_millis()));

    stage.player.order(PlayerOrder::Play(FILM));
    let again = stage.moment(|it| it.state == FilmState::Playing).await;
    assert!(again.at_ms < 500);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_film_is_played_to_its_end_although_every_answer_breaks_off() {
    let mut stage = Stage::new(Manner::BrokenAfter(900)).await;
    stage.open("av1.mp4");
    stage.facts().await;

    stage.player.order(PlayerOrder::Play(FILM));
    let over = stage.moment(|it| it.state == FilmState::Over).await;
    assert!((1_900..=2_100).contains(&over.at_ms), "{}", over.at_ms);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_jump_in_a_film_that_stands_still_shows_what_is_there() {
    for manner in [Manner::FromAnyPlace, Manner::OnlyWhole] {
        let mut stage = Stage::new(manner).await;
        stage.open("vp9.webm");
        assert!(stage.facts().await.has_sound);
        stage.player.order(PlayerOrder::Draw(FILM, Some(CANVAS)));
        stage.place().await;

        stage.player.order(PlayerOrder::Seek(FILM, 1_500));
        // The picture and the place come from two threads, so either can be first.
        let (mut there, mut is_drawn) = (None, false);
        while there.is_none() || !is_drawn {
            match stage.next().await {
                PlayerNews::Now(FILM, moment) if moment.at_ms == 1_500 => there = Some(moment),
                PlayerNews::Picture(FILM) => is_drawn = true,
                PlayerNews::Failed(_) => panic!("it failed"),
                _ => {}
            }
        }
        assert_eq!(there.unwrap().state, FilmState::Paused);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_song_is_open_without_pictures() {
    let mut stage = Stage::new(Manner::FromAnyPlace).await;
    stage.open("song.mp3");
    let facts = stage.facts().await;
    assert_eq!((facts.size, facts.has_sound), (None, true));
    let length = facts.length_ms.unwrap();
    assert!((1_900..=2_200).contains(&length), "{length}");
    let moment = stage.moment(|it| it.loaded_ms > 1_800).await;
    assert_eq!(moment.state, FilmState::Paused);
}

#[tokio::test(flavor = "multi_thread")]
async fn what_is_not_there_or_no_film_is_said_to_have_failed() {
    for name in ["nothing.mp4", "hevc.mp4", "text.mp4"] {
        let mut stage = Stage::new(Manner::FromAnyPlace).await;
        stage.open(name);
        while stage.next().await != PlayerNews::Failed(FILM) {}
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_film_that_is_closed_says_nothing_more() {
    let mut stage = Stage::new(Manner::FromAnyPlace).await;
    stage.open("av1.mp4");
    stage.facts().await;
    stage.player.order(PlayerOrder::Play(FILM));
    stage.player.order(PlayerOrder::Close(FILM));
    tokio::time::sleep(Duration::from_millis(100)).await;
    while stage.told.try_recv().is_ok() {}

    assert!(
        timeout(Duration::from_millis(400), stage.told.recv())
            .await
            .is_err()
    );
    assert!(stage.player.films.is_empty());
}
