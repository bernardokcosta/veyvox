//! Which games run, and which programs could be one.

use std::collections::HashSet;

use veyvox_protocol::ActivityKind;

use crate::{
    dictionary::{Dictionary, is_program},
    library::{Game, Library, key},
    processes::Process,
};

/// The most games shown at once. The server takes as many activities.
pub(crate) const MOST: usize = 5;
/// The most programs a person can choose from.
const MOST_PROGRAMS: usize = 300;
/// The most programs asked about.
const MOST_UNKNOWN: usize = 20;
const MOST_BINDINGS: usize = 50;
const LONGEST_FIELD: usize = 256;
/// These run without being used. They only count while they stream.
const STREAMING: [&str; 2] = ["obs", "streamlabs"];

/// A game somebody named and the program it runs as.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Binding {
    /// What others see.
    pub name: String,
    /// The program that has to run, in any letter case.
    pub process: String,
}

impl Binding {
    /// Only those that say something, and one for each program.
    pub(crate) fn sensible(all: Vec<Self>) -> Vec<Self> {
        let mut known = HashSet::new();
        let trimmed = all.into_iter().take(MOST_BINDINGS).map(|binding| Self {
            name: binding.name.trim().to_owned(),
            process: binding.process.trim().to_owned(),
        });

        trimmed
            .filter(|binding| {
                let fields = [&binding.name, &binding.process];
                fields
                    .iter()
                    .all(|text| (1..=LONGEST_FIELD).contains(&text.chars().count()))
                    && known.insert(binding.process.to_lowercase())
            })
            .collect()
    }
}

/// A running program a game can be tied to.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Program {
    /// What a person sees.
    pub label: String,
    /// What [`Binding::process`] is for it.
    pub process: String,
}

impl Program {
    fn of(process: &Process) -> Self {
        let windows = process.wine.as_ref().and_then(|wine| wine.programs.first());
        let name = windows.unwrap_or(&process.name);
        let is_windows = windows.is_some() || cfg!(windows);
        let label = without_ending(name).filter(|_| is_windows).unwrap_or(name);

        Self {
            label: label.to_owned(),
            process: name.clone(),
        }
    }
}

/// A game that runs, and the process it was recognized by.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Found {
    pub(crate) game: Game,
    pub(crate) process: Process,
}

/// The games that run: first those somebody named, then those of the list, then those the
/// library knows. Each is there once, however many processes it has or shops know it.
pub(crate) fn games(
    processes: &[Process],
    bindings: &[Binding],
    dictionary: &Dictionary,
    library: &Library,
    is_streaming: impl Fn() -> bool,
) -> Vec<Found> {
    let mut found = Games::default();
    for binding in bindings {
        found.add_named(binding, processes);
    }
    for (entry, process) in dictionary.running(processes) {
        let game = Game {
            id: entry.id.clone(),
            name: entry.name.clone(),
            kind: entry.kind,
        };
        let is_used = !STREAMING.contains(&entry.id.as_str()) || is_streaming();
        if is_used && !found.has_process(process) {
            found.add(game, process);
        }
    }
    for (game, process) in library.running(processes) {
        if !found.has_process(process) && !found.has_game(&game) {
            found.add(game, process);
        }
    }

    found.shown()
}

#[derive(Default)]
struct Games {
    all: Vec<Found>,
    ids: HashSet<String>,
    /// The names, as [`same_name`] writes them.
    names: HashSet<(ActivityKind, String)>,
    processes: HashSet<u32>,
}

impl Games {
    fn add(&mut self, game: Game, process: &Process) {
        self.ids.insert(game.id.clone());
        self.names.insert((game.kind, same_name(&game.name)));
        self.processes.insert(process.id);
        self.all.push(Found {
            game,
            process: process.clone(),
        });
    }

    /// It takes every process of its program, so that nothing else lists the game again.
    fn add_named(&mut self, binding: &Binding, processes: &[Process]) {
        let program = binding.process.to_lowercase();
        let mut running = processes
            .iter()
            .filter(|process| process.names().any(|name| is_program(name, &program)));
        let Some(first) = running.next() else {
            return;
        };

        let game = Game {
            id: format!("manual:{program}"),
            name: binding.name.clone(),
            kind: ActivityKind::Playing,
        };
        self.add(game, first);
        self.processes.extend(running.map(|process| process.id));
    }

    fn has_process(&self, process: &Process) -> bool {
        self.processes.contains(&process.id)
    }

    fn has_game(&self, game: &Game) -> bool {
        self.ids.contains(&game.id) || self.names.contains(&(game.kind, same_name(&game.name)))
    }

    /// A program that starts games is not what somebody plays while a game runs.
    fn shown(mut self) -> Vec<Found> {
        let is_playing = |found: &Found| found.game.kind == ActivityKind::Playing;
        let has_game = self
            .all
            .iter()
            .any(|found| is_playing(found) && !is_launcher(&found.game));
        if has_game {
            self.all
                .retain(|found| !is_playing(found) || !is_launcher(&found.game));
        }
        self.all.truncate(MOST);

        self.all
    }
}

fn is_launcher(game: &Game) -> bool {
    [&game.name, &game.id]
        .iter()
        .any(|text| text.to_lowercase().contains("launcher"))
}

/// A name as it is compared: `Honkai: Star Rail` and `honkai star-rail` are the same.
pub(crate) fn same_name(name: &str) -> String {
    let name = name.to_lowercase();
    name.chars()
        .filter(|letter| letter.is_alphanumeric())
        .collect()
}

/// Programs that run under Wine and belong to no game that was recognized: a person can be
/// asked what they are.
///
/// What works in or around the folder of a game belongs to it, like what reports its
/// crashes.
pub(crate) fn unknown_programs(processes: &[Process], games: &[Found]) -> Vec<Program> {
    let known: HashSet<_> = games.iter().map(|found| found.process.id).collect();
    let folders = games.iter().filter_map(|found| found.process.folder());
    let folders: Vec<_> = folders.map(key).collect();
    let is_near = |process: &Process| {
        let folder = process.folder().map(key);
        folder.is_some_and(|folder| {
            folders
                .iter()
                .any(|game| is_within(&folder, game) || is_within(game, &folder))
        })
    };

    let unknown = processes
        .iter()
        .filter(|process| process.wine.is_some())
        .filter(|process| !known.contains(&process.id) && !is_near(process))
        .map(Program::of)
        .filter(|program| without_ending(&program.process).is_some());
    listed(unknown, MOST_UNKNOWN)
}

fn is_within(folder: &str, other: &str) -> bool {
    let inside = folder.strip_prefix(other);
    inside.is_some_and(|inside| inside.is_empty() || inside.starts_with('/'))
}

/// The programs a person can tie a game to: their own, without those of the system.
pub(crate) fn programs(processes: &[Process]) -> Vec<Program> {
    let own = processes
        .iter()
        .filter(|process| process.wine.is_some() || !is_of_system(process));
    listed(own.map(Program::of), MOST_PROGRAMS)
}

/// Each once and in the order a person looks for them.
fn listed(programs: impl Iterator<Item = Program>, most: usize) -> Vec<Program> {
    let mut known = HashSet::new();
    let mut programs: Vec<_> = programs
        .filter(|program| known.insert(program.process.to_lowercase()))
        .collect();
    programs.sort_by_cached_key(|program| program.label.to_lowercase());
    programs.truncate(most);

    programs
}

fn without_ending(name: &str) -> Option<&str> {
    let (start, ending) = name.split_at_checked(name.len().checked_sub(4)?)?;
    ending.eq_ignore_ascii_case(".exe").then_some(start)
}

fn is_of_system(process: &Process) -> bool {
    const LINUX: [&str; 12] = [
        "/usr", "/bin", "/sbin", "/lib", "/lib32", "/lib64", "/etc", "/snap", "/run", "/proc",
        "/sys", "/var",
    ];
    const MACOS: [&str; 6] = ["/system", "/usr", "/bin", "/sbin", "/library", "/private"];

    let Some(program) = process.place() else {
        return false;
    };
    if cfg!(windows) {
        let system = std::env::var_os("SystemRoot");
        return system.is_some_and(|system| is_within(&program, &key(system.as_ref())));
    }
    let folders: &[&str] = if cfg!(target_os = "macos") {
        &MACOS
    } else {
        &LINUX
    };
    folders.iter().any(|folder| is_within(&program, folder))
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;
    use crate::{library::Shop, processes::Wine};

    const LIST: &str = r#"[
        {"id": "hsr", "name": "Honkai: Star Rail", "processes": ["StarRail.exe"]},
        {"id": "stardew", "name": "Stardew Valley", "processes": ["Stardew Valley.exe"]},
        {"id": "minecraft-launcher", "name": "Minecraft Launcher", "processes": ["minecraft-launcher"]},
        {"id": "mpv", "name": "mpv", "processes": ["mpv"], "type": "watching"},
        {"id": "obs", "name": "OBS Studio", "processes": ["obs"], "type": "streaming"}
    ]"#;

    /// A shop that knows games by the name of their process.
    struct Fake(&'static [(&'static str, &'static str, &'static str)]);

    impl Shop for Fake {
        fn game_of(&self, process: &Process) -> Option<Game> {
            let (_, id, name) = self.0.iter().find(|(known, ..)| *known == process.name)?;
            Some(Game {
                id: (*id).to_owned(),
                name: (*name).to_owned(),
                kind: ActivityKind::Playing,
            })
        }

        fn id_of(&self, _: &str) -> Option<String> {
            None
        }

        fn pictures_of(&self, _: &str) -> Vec<std::path::PathBuf> {
            Vec::new()
        }
    }

    fn running(names: &[&str]) -> Vec<Process> {
        (1..)
            .zip(names)
            .map(|(id, name)| Process::named(id, *name))
            .collect()
    }

    fn wine(id: u32, program: &str, folder: Option<&str>) -> Process {
        Process::named(id, "wine64-preloader").with_wine(Wine {
            programs: vec![program.to_owned()],
            folder: folder.map(Into::into),
        })
    }

    fn binding(name: &str, process: &str) -> Binding {
        Binding {
            name: name.to_owned(),
            process: process.to_owned(),
        }
    }

    fn find(processes: &[Process], bindings: &[Binding], shops: Vec<Box<dyn Shop>>) -> Vec<Found> {
        let list = Dictionary::read(LIST).expect("a list");
        games(processes, bindings, &list, &Library::of(shops), || false)
    }

    fn names(found: &[Found]) -> Vec<&str> {
        found.iter().map(|found| found.game.name.as_str()).collect()
    }

    #[rstest]
    #[case::in_order_of_the_list(&["Stardew Valley.exe", "StarRail.exe"], &["Honkai: Star Rail", "Stardew Valley"])]
    #[case::once_for_two_processes(&["StarRail.exe", "StarRail.exe"], &["Honkai: Star Rail"])]
    #[case::launcher_hides(&["minecraft-launcher", "StarRail.exe"], &["Honkai: Star Rail"])]
    #[case::launcher_alone(&["minecraft-launcher"], &["Minecraft Launcher"])]
    #[case::video_does_not_hide_it(&["mpv", "minecraft-launcher"], &["Minecraft Launcher", "mpv"])]
    #[case::nothing(&["systemd"], &[])]
    fn running_games_are_listed(#[case] processes: &[&str], #[case] expected: &[&str]) {
        assert_eq!(names(&find(&running(processes), &[], Vec::new())), expected);
    }

    #[test]
    fn games_of_shops_come_after_those_of_the_list() {
        let shop = Fake(&[
            ("steamgame", "steam-1", "Steam Only"),
            ("StarRail.exe", "steam-2", "HSR (Steam)"),
            ("reaper", "steam-3", "honkai star-rail"),
        ]);
        let other = Fake(&[
            ("steamgame", "gog-1", "GOG Only"),
            ("other", "gog-2", "Other"),
        ]);

        let processes = running(&["other", "steamgame", "StarRail.exe", "reaper"]);
        let found = find(&processes, &[], vec![Box::new(shop), Box::new(other)]);

        assert_eq!(names(&found), ["Honkai: Star Rail", "Steam Only", "Other"]);
    }

    #[test]
    fn there_are_never_more_than_the_server_takes() {
        let entries =
            (0..9).map(|at| format!(r#"{{"id": "{at}", "name": "{at}", "processes": ["g{at}"]}}"#));
        let list = format!("[{}]", entries.collect::<Vec<_>>().join(","));
        let list = Dictionary::read(&list).expect("a list");
        let processes: Vec<_> = (0..9)
            .map(|at| Process::named(at, format!("g{at}")))
            .collect();

        let found = games(&processes, &[], &list, &Library::default(), || false);
        assert_eq!(names(&found), ["0", "1", "2", "3", "4"]);
    }

    #[test]
    fn a_program_that_streams_counts_only_while_it_does() {
        let list = Dictionary::read(LIST).expect("a list");
        let found = |streams: bool| {
            games(&running(&["obs"]), &[], &list, &Library::default(), || {
                streams
            })
            .len()
        };

        assert_eq!((found(true), found(false)), (1, 0));
    }

    #[rstest]
    #[case::while_it_runs(&[("My Game", "mygame")], &["MyGame"], &["My Game"])]
    #[case::not_otherwise(&[("My Game", "mygame")], &["bash"], &[])]
    #[case::instead_of_the_known_game(&[("Farm", "Stardew Valley.exe")], &["Stardew Valley.exe"], &["Farm"])]
    #[case::before_others(&[("Mine", "MyGame")], &["Stardew Valley.exe", "MyGame"], &["Mine", "Stardew Valley"])]
    #[case::in_their_order(&[("One", "one"), ("Two", "two")], &["two", "one"], &["One", "Two"])]
    #[case::cut_by_linux(&[("Long", "a-very-long-name")], &["a-very-long-nam"], &["Long"])]
    #[case::all_its_processes(&[("Rail", "starrail.exe")], &["StarRail.exe", "StarRail.exe"], &["Rail"])]
    fn a_named_game_is_there_while_its_program_runs(
        #[case] bindings: &[(&str, &str)],
        #[case] processes: &[&str],
        #[case] expected: &[&str],
    ) {
        let bindings: Vec<_> = bindings
            .iter()
            .map(|(name, process)| binding(name, process))
            .collect();

        assert_eq!(
            names(&find(&running(processes), &bindings, Vec::new())),
            expected
        );
    }

    #[test]
    fn a_named_game_can_run_under_wine() {
        let found = find(
            &[wine(4, "Weird.exe", None)],
            &[binding("Weird", "weird.exe")],
            Vec::new(),
        );

        assert_eq!((names(&found), found[0].process.id), (vec!["Weird"], 4));
    }

    #[test]
    fn only_sensible_bindings_are_kept() {
        let long = "x".repeat(257);
        let bindings = vec![
            binding(" A ", " a "),
            binding("A again", "A"),
            binding("", "x"),
            binding("B", " "),
            binding("C", &long),
        ];

        assert_eq!(Binding::sensible(bindings), [binding("A", "a")]);
        let many = (0..60).map(|at| binding("A", &at.to_string())).collect();
        assert_eq!(Binding::sensible(many).len(), MOST_BINDINGS);
    }

    #[test]
    fn unknown_programs_belong_to_no_game() {
        let game = wine(1, "StarRail.exe", Some("/g/game"));
        let processes = [
            game,
            wine(2, "Helper.exe", Some("/g/game/bin")),
            wine(3, "Else.exe", Some("/g/else")),
            wine(4, "else.EXE", None),
            wine(5, "Cut by Linux", None),
            Process::named(6, "bash"),
        ];

        let found = find(&processes, &[], Vec::new());
        let unknown = unknown_programs(&processes, &found);
        let expected = Program {
            label: "Else".to_owned(),
            process: "Else.exe".to_owned(),
        };
        assert_eq!(unknown, [expected]);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_person_chooses_from_their_own_programs() {
        let game = |id| Process::named(id, "MyGame").with_program("/home/alice/games/MyGame");
        let processes = [
            Process::named(1, "bash").with_program("/usr/bin/bash"),
            game(2),
            wine(3, "Weird Game.exe", None).with_program("/usr/bin/wine64-preloader"),
            game(4),
            Process::named(5, "another"),
        ];

        let labels: Vec<_> = programs(&processes)
            .into_iter()
            .map(|program| program.label)
            .collect();
        assert_eq!(labels, ["another", "MyGame", "Weird Game"]);
    }

    #[cfg(windows)]
    #[test]
    fn a_person_chooses_from_programs_that_are_not_of_windows() {
        let system = std::env::var("SystemRoot").expect("a folder");
        let processes = [
            Process::named(1, "svchost.exe")
                .with_program(format!(r"{system}\System32\svchost.exe")),
            Process::named(2, "MyGame.exe").with_program(r"D:\Games\MyGame.exe"),
        ];

        let expected = Program {
            label: "MyGame".to_owned(),
            process: "MyGame.exe".to_owned(),
        };
        assert_eq!(programs(&processes), [expected]);
    }
}
