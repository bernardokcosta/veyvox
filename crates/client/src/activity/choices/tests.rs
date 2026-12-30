use rstest::rstest;

use super::*;

fn games(names: &[&str]) -> Vec<Activity> {
    let games = names
        .iter()
        .map(|name| Activity::new(ActivityKind::Playing, (*name).to_owned()));
    games.collect()
}

fn song() -> Activity {
    Activity::new(ActivityKind::Listening, "Song".to_owned())
}

fn shown(choices: &GameChoices, detected: &[Activity]) -> Vec<String> {
    let shown = choices.apply(detected).into_iter();
    shown.map(|activity| activity.name).collect()
}

fn strings(texts: &[&str]) -> Vec<String> {
    texts.iter().map(|text| (*text).to_owned()).collect()
}

fn manual(choices: &GameChoices) -> Vec<(&str, Option<&str>)> {
    let games = choices.manual().iter();
    games
        .map(|game| (game.name.as_str(), game.process.as_deref()))
        .collect()
}

#[rstest]
#[case::space("  My \t Game\n", Some("My Game"))]
#[case::cannot_be_seen("a\u{0}b\u{7f}", Some("a b"))]
#[case::nothing(" \n ", None)]
fn names_are_one_line(#[case] name: &str, #[case] expected: Option<&str>) {
    let mut choices = GameChoices::default();
    choices.add(name, None);

    let expected: Vec<_> = expected.map(|name| (name, None)).into_iter().collect();
    assert_eq!(manual(&choices), expected);
}

#[test]
fn long_names_are_cut_between_letters() {
    let mut choices = GameChoices::default();
    choices.add(&"🎮".repeat(100), Some(&"x".repeat(300)));

    let game = &choices.manual()[0];
    assert_eq!(game.name, "🎮".repeat(64));
    assert_eq!(
        game.process.as_ref().map(String::len),
        Some(LONGEST_PROCESS)
    );
}

#[test]
fn a_game_is_added_once() {
    let mut choices = GameChoices::default();
    choices.add("Game", None);
    choices.add("Other", Some("other.exe"));
    choices.add(" GAME", Some("game.exe"));

    assert_eq!(
        manual(&choices),
        [("Other", Some("other.exe")), ("GAME", Some("game.exe"))]
    );
    assert_eq!(
        choices.bound().collect::<Vec<_>>(),
        [("Other", "other.exe"), ("GAME", "game.exe")]
    );
    assert!(!choices.shows_always());
}

#[test]
fn with_too_many_games_the_oldest_goes() {
    let mut choices = GameChoices::default();
    for number in 0..=MOST_MANUAL {
        assert_eq!(choices.has_space(), number < MOST_MANUAL);
        choices.add(&number.to_string(), None);
    }

    assert_eq!(choices.manual().len(), MOST_MANUAL);
    assert!(!choices.is_manual("0") && choices.is_manual("1"));
}

#[test]
fn a_game_with_another_name_stays_where_it_is() {
    let mut choices = GameChoices::default();
    choices.add("A", Some("a.exe"));
    choices.add("B", None);
    choices.hide("A", true);
    choices.set_order(&strings(&["b", "a"]));

    choices.rename_manual("a", " New ");
    assert_eq!(manual(&choices), [("New", Some("a.exe")), ("B", None)]);
    assert!(choices.is_hidden("New") && !choices.is_hidden("A"));
    assert_eq!(choices.ordered(strings(&["new", "b"])), ["b", "new"]);

    let before = choices.clone();
    choices.rename_manual("New", "b");
    choices.rename_manual("New", " ");
    choices.rename_manual("Gone", "C");
    assert_eq!(choices, before, "the name is taken, empty, or of no game");
    choices.rename_manual("New", "NEW");
    assert_eq!(choices.manual()[0].name, "NEW");
}

#[rstest]
#[case::with_a_program(Some("a.exe"), true, true, false)]
#[case::only_by_name(None, false, false, false)]
#[case::found_as_well(None, true, false, true)]
fn a_removed_game_is_forgotten_unless_it_is_a_real_one(
    #[case] process: Option<&str>,
    #[case] is_running: bool,
    #[case] goes_too: bool,
    #[case] stays_hidden: bool,
) {
    let mut choices = GameChoices::default();
    choices.add("A", process);
    choices.hide("A", true);

    assert_eq!(choices.remove_manual("a", is_running), goes_too);
    assert_eq!(
        (choices.manual().len(), choices.is_hidden("A")),
        (0, stays_hidden)
    );
}

#[test]
fn games_without_a_program_are_always_there() {
    let mut choices = GameChoices::default();
    choices.add("Mine", None);
    choices.add("Bound", Some("bound.exe"));
    choices.add("found", None);
    assert!(choices.shows_always());

    let detected = [games(&["Found"]), vec![song()]].concat();
    assert_eq!(shown(&choices, &detected), ["Mine", "Found", "Song"]);
}

#[test]
fn hidden_games_are_not_shown() {
    let mut choices = GameChoices::default();
    choices.add("Mine", None);
    for name in ["mine", "A", "song"] {
        choices.hide(name, true);
    }
    choices.hide(" ", true);
    assert_eq!(choices.hidden(), ["mine", "a", "song"]);

    let detected = [games(&["A", "B"]), vec![song()]].concat();
    assert_eq!(
        shown(&choices, &detected),
        ["B", "Song"],
        "music is no game"
    );
    choices.hide("a", false);
    assert_eq!(shown(&choices, &detected), ["A", "B", "Song"]);
}

#[test]
fn games_are_in_their_order_and_music_stays_where_it_is() {
    let mut choices = GameChoices::default();
    choices.set_order(&strings(&["c", "gone", "b"]));

    let detected = [games(&["A", "B"]), vec![song()], games(&["D", "C"])].concat();
    assert_eq!(shown(&choices, &detected), ["C", "B", "Song", "A", "D"]);
    assert_eq!(choices.ordered(strings(&["a", "b", "c"])), ["c", "b", "a"]);
}

#[test]
fn a_game_can_have_another_name() {
    let mut choices = GameChoices::default();
    choices.rename("Game", Some(" Mine "));
    assert_eq!(choices.name_for("GAME "), Some("Mine"));

    choices.rename("game", Some("Other"));
    assert_eq!(choices.names(), [("game".to_owned(), "Other".to_owned())]);
    choices.rename("game", Some("game"));
    assert_eq!(choices.name_for("game"), None, "it is its own");
    choices.rename("game", Some("Other"));
    choices.rename("game", None);
    assert!(choices.is_empty());
}

#[test]
fn the_oldest_names_are_forgotten() {
    let mut choices = GameChoices::default();
    for number in 0..=MOST_KNOWN {
        choices.rename(&number.to_string(), Some("Name"));
        choices.hide(&number.to_string(), true);
    }

    assert_eq!(
        (choices.name_for("0"), choices.name_for("1")),
        (None, Some("Name"))
    );
    assert_eq!(choices.names().len(), MOST_KNOWN);
    assert_eq!(
        (choices.hidden().len(), choices.is_hidden("0")),
        (MOST_KNOWN, false)
    );
}

#[test]
fn what_was_kept_is_cleaned() {
    let kept = r#"{
        "manual": [
            {"name": " A ", "process": " "}, {"name": "a", "process": "x"},
            {"name": "", "process": null}, {"name": "B", "process": "b.exe"}
        ],
        "hidden": ["X", "x ", ""],
        "names": [["a", " One "], ["", "Two"], ["b", " "]],
        "more": 1
    }"#;
    let choices: GameChoices = serde_json::from_str(kept).expect("choices");
    let choices = choices.sensible();

    assert_eq!(manual(&choices), [("A", None), ("B", Some("b.exe"))]);
    assert_eq!(choices.hidden(), ["x"]);
    assert_eq!(choices.names(), [("a".to_owned(), "One".to_owned())]);
    let again = serde_json::to_string(&choices).expect("JSON");
    assert_eq!(
        serde_json::from_str::<GameChoices>(&again).expect("choices"),
        choices
    );
}

#[rstest]
#[case::down("a", true, &["b", "a", "c"])]
#[case::up("c", false, &["a", "c", "b"])]
#[case::at_the_top("a", false, &["a", "b", "c"])]
#[case::at_the_bottom("c", true, &["a", "b", "c"])]
#[case::unknown("x", true, &["a", "b", "c"])]
fn a_key_moves_by_one(#[case] key: &str, #[case] is_down: bool, #[case] expected: &[&str]) {
    let mut keys = strings(&["a", "b", "c"]);
    move_by(&mut keys, key, is_down);

    assert_eq!(keys, expected);
}

#[rstest]
#[case::down("a", "c", &["b", "c", "a"])]
#[case::up("c", "a", &["c", "a", "b"])]
#[case::itself("b", "b", &["a", "b", "c"])]
#[case::unknown("x", "a", &["a", "b", "c"])]
fn a_key_moves_to_where_another_is(
    #[case] key: &str,
    #[case] target: &str,
    #[case] expected: &[&str],
) {
    let mut keys = strings(&["a", "b", "c"]);
    move_to(&mut keys, key, target);

    assert_eq!(keys, expected);
}
