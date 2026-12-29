use rstest::rstest;
use serde_json::json;
use veyvox_protocol::ActivityKind;

use super::*;
use crate::media::Track;

fn shared() -> Shared {
    let shared = Shared::new(None);
    let list = json!([{"id": "a", "name": "Game A", "processes": ["a.exe"]}]).to_string();
    *shared.dictionary.lock() = Dictionary::read(&list).expect("a list").into();
    shared
}

fn names(shared: &Shared) -> Vec<String> {
    let activities = shared.activities.borrow();
    activities
        .iter()
        .map(|activity| activity.name.clone())
        .collect()
}

fn look(shared: &Shared, names: &[&str]) -> Vec<u32> {
    let processes: Vec<_> = (1..)
        .zip(names)
        .map(|(id, name)| Process::named(id, *name))
        .collect();
    shared.look(&processes, &Library::default())
}

#[test]
fn games_are_told_once_as_long_as_nothing_changes() {
    let shared = shared();
    let mut told = shared.activities.subscribe();

    look(&shared, &["a.exe"]);
    assert!(told.has_changed().expect("a sender"));
    told.mark_unchanged();
    look(&shared, &["a.exe", "b.exe"]);
    assert!(!told.has_changed().expect("a sender"));
    assert_eq!(names(&shared), ["Game A"]);
    look(&shared, &[]);
    assert_eq!(names(&shared), [""; 0]);
}

#[test]
fn games_somebody_named_are_found() {
    let shared = shared();
    let binding = Binding {
        name: "Mine".to_owned(),
        process: "b.exe".to_owned(),
    };
    *shared.bindings.lock() = [binding].into();

    look(&shared, &["a.exe", "B.exe"]);
    assert_eq!(names(&shared), ["Mine", "Game A"]);
}

#[test]
fn processes_of_netease_are_handed_on() {
    assert_eq!(
        look(&shared(), &["a.exe", "CloudMusic.exe", "cloudmusic.exe"]),
        [2, 3]
    );
}

#[test]
fn what_plays_comes_after_games() {
    let shared = shared();
    look(&shared, &["a.exe"]);
    shared.hear(News::Plays(Track {
        title: "Song".to_owned(),
        ..Track::default()
    }));
    assert_eq!(names(&shared), ["Game A", "Song"]);

    shared.hear(News::PlaysHidden);
    assert_eq!(names(&shared), ["Game A", "Song"]);
    assert!(*shared.hides_music.borrow());
}

#[rstest]
#[case::says_it(json!({"name": "Own"}), "1", "Own")]
#[case::known_id(json!({}), "1216669957799018608", "osu!lazer")]
#[case::unknown(json!({}), "1", "Unknown game")]
fn a_game_that_tells_something_has_a_name(
    #[case] activity: serde_json::Value,
    #[case] client: &str,
    #[case] expected: &str,
) {
    let push = Push::test(client, &activity);

    let activity = shared().named(push);
    assert_eq!(
        (activity.name.as_str(), activity.kind),
        (expected, ActivityKind::Playing)
    );
}

#[test]
fn a_game_without_a_name_has_that_of_its_program() {
    let shared = shared();
    let program = std::env::current_exe().expect("a program");
    let program = program.file_name().expect("a name").to_string_lossy();
    let list = json!([{"id": "test", "name": "This Test", "processes": [program]}]);
    let list = Dictionary::read(&list.to_string()).expect("a list");
    *shared.dictionary.lock() = list.into();

    let push = Push {
        process: Some(std::process::id()),
        ..Push::test("1", &json!({}))
    };
    assert_eq!(shared.named(push).name, "This Test");
}

/// Watches this computer for a minute, to see what that costs. It says only how many
/// processes there are, and listens at no place games know.
///
/// ```text
/// cargo test --release -p veyvox-activity --lib what_it_costs -- --ignored --nocapture
/// ```
#[tokio::test]
#[ignore = "it takes a minute and tests nothing"]
#[expect(clippy::print_stdout, reason = "it is what this is for")]
async fn what_it_costs() {
    const PASSES: u32 = 20;
    let time = |what: &str, work: &dyn Fn() -> usize| {
        let start = Instant::now();
        let count = (0..PASSES).map(|_| work()).last().unwrap_or_default();
        println!("{what}: {:?} each, {count} found", start.elapsed() / PASSES);
    };
    let places = Places::here().expect("a home");
    let list = Dictionary::read(GAMES).expect("a list");
    let library = Library::read(&places);
    let running = processes::list();

    time("listing processes", &|| processes::list().len());
    time("finding games", &|| {
        detect::games(&running, &[], &list, &library, || false).len()
    });
    time("reading what shops installed", &|| {
        Library::read(&places);
        0
    });
    time("listing programs to choose from", &|| {
        processes::own().len()
    });

    // The list of games is not fetched.
    let nowhere = std::net::SocketAddr::from(([127, 0, 0, 1], 9));
    let http = Client::builder().resolve("raw.githubusercontent.com", nowhere);
    let folder = tempfile::tempdir().expect("a folder");
    let _ = crate::testing::http();
    let options = Options {
        folder: folder.path().to_owned(),
        http: http.build().expect("a client"),
    };
    let shared = Arc::new(Shared::new(Some(places)));
    let (players, netease) = watch::channel(Vec::new());
    let hearing = Arc::clone(&shared);
    let _players = media::listen(&Handle::current(), netease, move |news| hearing.hear(news));
    let watching = shared.scan(options, players);
    let _ = tokio::time::timeout(Duration::from_mins(1), watching).await;
}
