use rstest::rstest;
use veyvox_call::engine::Place;

use super::*;

const FILM: FilmId = FilmId(1);

#[test]
fn a_film_is_what_its_news_say() {
    let mut showing = Showing::default();
    let facts = FilmFacts {
        length_ms: Some(2_000),
        size: Some((96, 54)),
        has_sound: true,
    };
    showing.hear(&PlayerNews::Opened(FILM, facts));
    assert_eq!((showing.phase, showing.facts), (Phase::Open, facts));

    let place = Place {
        name: "somewhere".to_owned(),
        width: 96,
        height: 54,
        is_on_card: false,
    };
    showing.hear(&PlayerNews::Placed(FILM, Some(place)));
    assert!(showing.is_seen);

    showing.hear(&PlayerNews::Failed(FILM));
    assert_eq!((showing.phase, showing.is_seen), (Phase::Failed, false));
}

#[rstest]
#[case(FilmState::Paused, false)]
#[case(FilmState::Waiting, true)]
#[case(FilmState::Playing, true)]
#[case(FilmState::Over, false)]
fn a_film_that_waits_for_more_is_one_that_plays(#[case] state: FilmState, #[case] expected: bool) {
    let moment = FilmMoment {
        state,
        ..FilmMoment::default()
    };
    let showing = Showing {
        moment,
        ..Showing::default()
    };
    assert_eq!(showing.is_wanted(), expected);
}

#[test]
fn only_files_of_the_server_are_asked_for_there() {
    let server: Origin = "https://chat.example.com".parse().unwrap();
    assert_eq!(
        source_of("/api/uploads/a.mp4", Some(&server)),
        FilmSource::Server("https://chat.example.com/api/uploads/a.mp4".to_owned())
    );
    let elsewhere = "https://example.com/a.mp4";
    assert_eq!(
        source_of(elsewhere, Some(&server)),
        FilmSource::Outside(elsewhere.to_owned())
    );
}
