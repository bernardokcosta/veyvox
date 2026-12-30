//! The games that are known by the programs they run as.

mod local;
mod remote;

use std::collections::HashMap;

use serde_json::Value;
use veyvox_protocol::ActivityKind;

use crate::processes::Process;

pub(crate) use local::Shelf;
pub(crate) use remote::{ADDRESS, sync};

/// The longest name Linux keeps of a program: `minecraft-launcher` runs as `minecraft-launc`.
const CUT: usize = 15;

/// A game, or another program people may see somebody use.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Entry {
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) kind: ActivityKind,
    /// The names of its programs, in lower case.
    programs: Vec<String>,
    /// Parts of command lines in lower case, for games that run inside another program.
    patterns: Vec<String>,
}

impl Entry {
    /// Reads an entry. Nothing if it is wrong or could match no program.
    fn read(value: &Value) -> Option<Self> {
        let patterns = value
            .get("cmdlinePatterns")
            .and_then(names)
            .unwrap_or_default();
        let programs = value.get("processes").and_then(names)?;
        if programs.is_empty() && patterns.is_empty() {
            return None;
        }

        Some(Self {
            id: filled(value.get("id")?)?.to_owned(),
            name: filled(value.get("name")?)?.to_owned(),
            kind: match value.get("type").and_then(Value::as_str) {
                Some("listening") => ActivityKind::Listening,
                Some("watching") => ActivityKind::Watching,
                Some("streaming") => ActivityKind::Streaming,
                _ => ActivityKind::Playing,
            },
            programs,
            patterns,
        })
    }
}

fn filled(value: &Value) -> Option<&str> {
    value.as_str().filter(|text| !text.is_empty())
}

/// All names of a list in lower case. Nothing if one of them is none.
fn names(list: &Value) -> Option<Vec<String>> {
    list.as_array()?
        .iter()
        .map(|name| filled(name).map(str::to_lowercase))
        .collect()
}

/// All known games. Those that come first are the ones shown first.
#[derive(Debug, Default)]
pub(crate) struct Dictionary {
    pub(crate) version: u64,
    entries: Vec<Entry>,
    /// Which entries a program of this name belongs to.
    by_name: HashMap<String, Vec<usize>>,
    /// The same for the names that Linux cuts.
    by_cut_name: HashMap<String, Vec<usize>>,
}

impl Dictionary {
    /// Reads a list of games. Wrong entries are left out; nothing is left without any.
    ///
    /// The oldest lists have no version and are only the list.
    pub(crate) fn read(text: &str) -> Option<Self> {
        let list: Value = serde_json::from_str(text).ok()?;
        let (version, games) = match &list {
            Value::Array(games) => (0, games),
            _ => (
                list.get("version")?.as_u64()?,
                list.get("games")?.as_array()?,
            ),
        };

        Self::new(version, games.iter().filter_map(Entry::read).collect())
    }

    fn new(version: u64, entries: Vec<Entry>) -> Option<Self> {
        if entries.is_empty() {
            return None;
        }

        let mut by_name = HashMap::<_, Vec<_>>::new();
        let mut by_cut_name = HashMap::<_, Vec<_>>::new();
        for (at, entry) in entries.iter().enumerate() {
            for name in &entry.programs {
                by_name.entry(name.clone()).or_default().push(at);
                if let Some((start, _)) = name
                    .split_at_checked(CUT)
                    .filter(|(_, rest)| !rest.is_empty())
                {
                    by_cut_name.entry(start.to_owned()).or_default().push(at);
                }
            }
        }

        Some(Self {
            version,
            entries,
            by_name,
            by_cut_name,
        })
    }

    /// The games that run, each with the first process that is one of it, in the order of
    /// the list.
    pub(crate) fn running<'a>(&self, processes: &'a [Process]) -> Vec<(&Entry, &'a Process)> {
        let mut found: Vec<Option<&Process>> = vec![None; self.entries.len()];
        for process in processes {
            for at in self.known_by_name(process) {
                found[at].get_or_insert(process);
            }
        }

        // Few games are known by it, so not every command line is looked at for each.
        let patterned = self.entries.iter().enumerate();
        for (at, entry) in patterned.filter(|(_, entry)| !entry.patterns.is_empty()) {
            let first = processes.iter().find(|process| {
                found[at].is_some_and(|known| std::ptr::eq(known, *process))
                    || entry.patterns.iter().any(|part| process.command_has(part))
            });
            found[at] = first;
        }

        let entries = self.entries.iter().zip(found);
        entries
            .filter_map(|(entry, process)| Some((entry, process?)))
            .collect()
    }

    /// The first game a process is one of.
    pub(crate) fn game_of(&self, process: &Process) -> Option<&Entry> {
        let games = self.running(std::slice::from_ref(process));
        games.first().map(|(entry, _)| *entry)
    }

    fn known_by_name(&self, process: &Process) -> impl Iterator<Item = usize> {
        process.names().flat_map(|name| {
            let whole = self.by_name.get(name);
            let cut = (name.len() == CUT)
                .then(|| self.by_cut_name.get(name))
                .flatten();

            whole.into_iter().chain(cut).flatten().copied()
        })
    }
}

/// Whether the name a program runs as is another one, or what Linux leaves of it.
/// Both are in lower case.
pub(crate) fn is_program(running: &str, wanted: &str) -> bool {
    running == wanted || (running.len() == CUT && wanted.len() > CUT && wanted.starts_with(running))
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;
    use crate::processes::Wine;

    /// The list that comes with the program.
    fn shipped() -> Dictionary {
        Dictionary::read(crate::GAMES).expect("a list of games")
    }

    fn list(games: &str) -> Dictionary {
        Dictionary::read(&format!(r#"{{"version": 1, "games": {games}}}"#)).expect("a list")
    }

    fn game_of(dictionary: &Dictionary, process: &Process) -> Option<String> {
        dictionary.game_of(process).map(|entry| entry.name.clone())
    }

    #[rstest]
    #[case::any_letter_case("CS2.exe", true)]
    #[case::another_name("cs2", true)]
    #[case::another_program("csgo", false)]
    #[case::only_the_start("cs2_beta", false)]
    fn a_game_is_known_by_the_name_of_its_program(#[case] running: &str, #[case] known: bool) {
        let games = list(r#"[{"id": "a", "name": "A", "processes": ["cs2.exe", "cs2"]}]"#);
        let found = game_of(&games, &Process::named(1, running));

        assert_eq!(found.is_some(), known);
    }

    #[rstest]
    #[case::cut("minecraft-launc", true)]
    #[case::shorter("minecraft-laun", false)]
    #[case::other_end("minecraft-launx", false)]
    #[case::longer("minecraft-launc2", false)]
    #[case::short_name("supertuxkart", true)]
    #[case::short_name_cut("supertuxkar", false)]
    fn names_that_linux_cuts_are_known(#[case] running: &str, #[case] known: bool) {
        let games = list(
            r#"[{"id": "a", "name": "A", "processes": ["minecraft-launcher", "supertuxkart"]}]"#,
        );
        let found = game_of(&games, &Process::named(1, running));

        assert_eq!(found.is_some(), known);
        let wanted = ["minecraft-launcher", "supertuxkart"];
        assert_eq!(
            wanted.iter().any(|wanted| is_program(running, wanted)),
            known
        );
    }

    #[rstest]
    #[case(
        "java net.fabricmc.loader.impl.launch.knot.KnotClient --username alice",
        true
    )]
    #[case("/usr/bin/java net.minecraft.client.main.Main --version 1.21", true)]
    #[case("java --launchTarget forgeclient", true)]
    #[case("java --launchTarget forgeserver nogui", false)]
    #[case("java -Xmx4G net.minecraft.server.Main nogui", false)]
    #[case("java -jar server.jar nogui", false)]
    #[case("/usr/share/code/code --type=renderer", false)]
    fn minecraft_is_known_by_how_java_runs_it(#[case] command: &str, #[case] known: bool) {
        let process = Process::named(1, "java").with_command(command);

        let expected = known.then(|| "Minecraft".to_owned());
        assert_eq!(game_of(&shipped(), &process), expected);
    }

    #[rstest]
    #[case("StarRail.exe", "Honkai: Star Rail")]
    #[case("ZenlessZoneZero.exe", "Zenless Zone Zero")]
    #[case("GenshinImpact.exe", "Genshin Impact")]
    #[case("Stardew Valley.exe", "Stardew Valley")]
    fn games_are_known_under_wine(#[case] program: &str, #[case] expected: &str) {
        let loader = "/runners/bin/wine64-preloader";
        let process = Process::named(3, "wine64-preloader").with_wine(Wine {
            programs: vec![program.to_owned()],
            folder: None,
        });

        assert_eq!(
            game_of(&shipped(), &process.with_program(loader)).as_deref(),
            Some(expected)
        );
    }

    #[test]
    fn running_games_come_in_the_order_of_the_list_with_their_first_process() {
        let games = list(
            r#"[{"id": "a", "name": "A", "processes": ["a"]},
                {"id": "b", "name": "B", "processes": ["b"], "cmdlinePatterns": ["--b"]}]"#,
        );
        let processes = [
            Process::named(1, "java").with_command("java --B"),
            Process::named(2, "b"),
            Process::named(3, "a"),
            Process::named(4, "a"),
        ];

        let found = games.running(&processes);
        let found: Vec<_> = found
            .iter()
            .map(|(entry, process)| (&*entry.id, process.id))
            .collect();
        assert_eq!(found, [("a", 3), ("b", 1)]);
    }

    #[test]
    fn the_shipped_list_is_whole() {
        let games: Value = serde_json::from_str(crate::GAMES).expect("JSON");
        let shipped = shipped();

        assert_eq!(shipped.version, 3);
        assert_eq!(
            Some(shipped.entries.len()),
            games["games"].as_array().map(Vec::len)
        );
        let mut ids: Vec<_> = shipped.entries.iter().map(|entry| &entry.id).collect();
        let place = |id| ids.iter().position(|known| *known == id);
        assert!(
            place("minecraft") < place("minecraft-launcher"),
            "the game wins"
        );
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), shipped.entries.len(), "ids are unique");
    }

    #[rstest]
    #[case::osu_under_wine("osu!.exe", true)]
    #[case::osu("osu!", true)]
    #[case::obs("obs", true)]
    #[case::java("java", false)]
    #[case::wesnoth_server("wesnothd", false)]
    #[case::luanti_server("luantiserver", false)]
    #[case::minetest_server("minetestserver", false)]
    #[case::teeworlds_server("teeworlds_srv", false)]
    fn the_shipped_list_knows_games_and_no_servers(#[case] program: &str, #[case] known: bool) {
        let found = game_of(&shipped(), &Process::named(1, program));

        assert_eq!(found.is_some(), known);
    }

    #[rstest]
    #[case::nothing_to_match(r#"{"id": "x", "name": "X", "processes": []}"#)]
    #[case::empty_pattern(r#"{"id": "x", "name": "X", "processes": [], "cmdlinePatterns": [""]}"#)]
    #[case::number(r#"{"id": "x", "name": "X", "processes": ["ok", 5]}"#)]
    #[case::no_name(r#"{"id": "x", "name": "", "processes": ["ok"]}"#)]
    #[case::no_id(r#"{"name": "X", "processes": ["ok"]}"#)]
    fn wrong_entries_are_left_out(#[case] entry: &str) {
        let good = r#"{"id": "a", "name": "A", "processes": ["a"]}"#;

        assert!(Dictionary::read(&format!("[{entry}]")).is_none());
        let mixed = Dictionary::read(&format!("[{entry}, {good}]")).expect("the good one");
        assert_eq!(mixed.entries.len(), 1);
    }

    #[rstest]
    #[case(r#""watching""#, ActivityKind::Watching)]
    #[case(r#""listening""#, ActivityKind::Listening)]
    #[case(r#""streaming""#, ActivityKind::Streaming)]
    #[case(r#""playing""#, ActivityKind::Playing)]
    #[case(r#""something""#, ActivityKind::Playing)]
    #[case("null", ActivityKind::Playing)]
    fn what_an_entry_is_defaults_to_a_game(#[case] kind: &str, #[case] expected: ActivityKind) {
        let games = list(&format!(
            r#"[{{"id": "a", "name": "A", "processes": ["a"], "type": {kind}}}]"#
        ));

        assert_eq!(games.entries[0].kind, expected);
    }

    #[rstest]
    #[case::versioned(
        r#"{"version": 7, "games": [{"id": "a", "name": "A", "processes": ["a"]}]}"#,
        Some(7)
    )]
    #[case::oldest(r#"[{"id": "a", "name": "A", "processes": ["a"]}]"#, Some(0))]
    #[case::empty(r#"{"version": 1, "games": []}"#, None)]
    #[case::no_games(r#"{"version": 1}"#, None)]
    #[case::text(r#""nope""#, None)]
    #[case::broken("{ this is not json", None)]
    fn a_list_has_a_version_and_games(#[case] text: &str, #[case] expected: Option<u64>) {
        let version = Dictionary::read(text).map(|dictionary| dictionary.version);

        assert_eq!(version, expected);
    }
}
