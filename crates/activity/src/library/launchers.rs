//! Games that Heroic, Bottles and Lutris installed. Most of them are for Windows, so they
//! are known by the program that runs under Wine and the folder it runs in.

use std::path::{Path, PathBuf};

use veyvox_protocol::ActivityKind;

use super::{Folder, Game, Shop, bottles, heroic, is_same_name, lutris};
use crate::processes::Process;

/// More games than anybody has. A list with more is no list of games.
const MOST: usize = 2000;

/// A game one of the launchers installed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Installed {
    pub(super) id: String,
    pub(super) name: String,
    /// The programs of Windows it can run as, in lower case.
    pub(super) programs: Vec<String>,
    /// Where it runs, if the launcher says so.
    pub(super) folder: Option<Folder>,
    /// The picture the launcher has for it.
    pub(super) picture: Option<PathBuf>,
}

impl Installed {
    /// Whether a process is this game. The name of a program alone says little, as many
    /// are called `game.exe`: if the folder is known, it has to be the right one.
    fn is(&self, process: &Process) -> bool {
        if process.wine.is_none() {
            return self.folder.as_ref().is_some_and(|folder| {
                process.place().is_some_and(|place| folder.holds(&place))
                    || folder.is_entered_in(process.command())
            });
        }

        let is_program = process
            .names()
            .skip(1)
            .any(|name| self.programs.iter().any(|program| program == name));
        match &self.folder {
            Some(folder) => {
                let works_there = process.folder().map(super::key);
                (is_program || self.programs.is_empty())
                    && (works_there.is_some_and(|place| folder.holds(&place))
                        || folder.is_named_in(process.command()))
            }
            None => is_program,
        }
    }
}

/// The games of the three launchers.
pub(super) struct Launchers {
    games: Vec<Installed>,
}

impl Launchers {
    pub(super) fn read(home: &Path) -> Self {
        let mut games = Vec::new();
        for folder in [
            ".config/heroic",
            ".var/app/com.heroicgameslauncher.hgl/config/heroic",
        ] {
            games.extend(heroic::games(&home.join(folder)).into_iter().take(MOST));
        }
        for folder in [
            ".local/share/bottles/bottles",
            ".var/app/com.usebottles.bottles/data/bottles/bottles",
        ] {
            games.extend(bottles::games(&home.join(folder)).take(MOST));
        }
        for folder in [
            ".config/lutris/games",
            ".var/app/net.lutris.Lutris/config/lutris/games",
        ] {
            games.extend(lutris::games(&home.join(folder), home).take(MOST));
        }

        Self { games }
    }
}

impl Shop for Launchers {
    fn game_of(&self, process: &Process) -> Option<Game> {
        let game = self.games.iter().find(|game| game.is(process))?;

        Some(Game {
            id: game.id.clone(),
            name: game.name.clone(),
            kind: ActivityKind::Playing,
        })
    }

    fn id_of(&self, name: &str) -> Option<String> {
        let game = self
            .games
            .iter()
            .find(|game| is_same_name(&game.name, name))?;
        Some(game.id.clone())
    }

    fn pictures_of(&self, id: &str) -> Vec<PathBuf> {
        let game = self.games.iter().find(|game| game.id == id);
        game.and_then(|game| game.picture.clone())
            .into_iter()
            .collect()
    }
}

fn is_windows(name: &str) -> bool {
    Path::new(name)
        .extension()
        .is_some_and(|ending| ending.eq_ignore_ascii_case("exe"))
}

/// The names of the programs of Windows among some paths, in lower case.
pub(super) fn programs<'a>(paths: impl IntoIterator<Item = Option<&'a str>>) -> Vec<String> {
    let mut programs = Vec::new();
    for path in paths.into_iter().flatten() {
        let name = path.rsplit(['\\', '/']).find(|part| !part.is_empty());
        let name = name.unwrap_or_default().to_lowercase();
        if is_windows(&name) && !programs.contains(&name) {
            programs.push(name);
        }
    }

    programs
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;
    use crate::processes::Wine;

    fn game(program: Option<&str>, folder: Option<&str>) -> Launchers {
        Launchers {
            games: vec![Installed {
                id: "heroic-epic-A".to_owned(),
                name: "A".to_owned(),
                programs: program.map(str::to_owned).into_iter().collect(),
                folder: folder.map(|folder| Folder::new(folder.into())),
                picture: None,
            }],
        }
    }

    #[rstest]
    #[case::in_its_folder("A.exe", "/games/a/bin", "", Some("a.exe"), Some("/games/a"), true)]
    #[case::elsewhere("A.exe", "/elsewhere", "", Some("a.exe"), Some("/games/a"), false)]
    #[case::started_from_its_folder(
        "A.exe",
        "/elsewhere",
        r"Z:\games\a\A.exe",
        Some("a.exe"),
        Some("/games/a"),
        true
    )]
    #[case::another_program("B.exe", "/games/a", "", Some("a.exe"), Some("/games/a"), false)]
    #[case::folder_unknown("A.exe", "/any", "", Some("a.exe"), None, true)]
    #[case::folder_unknown_and_another("B.exe", "/any", "", Some("a.exe"), None, false)]
    #[case::program_unknown("Any.exe", "/games/a", "", None, Some("/games/a"), true)]
    #[case::nothing_known("Any.exe", "/games/a", "", None, None, false)]
    fn a_game_under_wine_is_known_by_program_and_folder(
        #[case] runs: &str,
        #[case] works_in: &str,
        #[case] command: &str,
        #[case] program: Option<&str>,
        #[case] folder: Option<&str>,
        #[case] expected: bool,
    ) {
        let process = Process::named(1, "wine64-preloader")
            .with_program("/runner/wine64-preloader")
            .with_command(command)
            .with_wine(Wine {
                programs: vec![runs.to_owned()],
                folder: Some(works_in.into()),
            });

        assert_eq!(game(program, folder).game_of(&process).is_some(), expected);
    }

    #[rstest]
    #[case::inside("/games/a/bin/game", "game", Some("/games/a"), true)]
    #[case::started_from_inside("/usr/bin/bash", "bash /games/a/start.sh", Some("/games/a"), true)]
    #[case::neighbor("/games/ab/game", "game", Some("/games/a"), false)]
    #[case::folder_unknown("/usr/bin/bash", "bash", None, false)]
    fn another_game_is_known_by_its_folder(
        #[case] program: &str,
        #[case] command: &str,
        #[case] folder: Option<&str>,
        #[case] expected: bool,
    ) {
        let process = Process::named(1, "game")
            .with_program(program)
            .with_command(command);

        assert_eq!(
            game(Some("a.exe"), folder).game_of(&process).is_some(),
            expected
        );
    }

    #[test]
    fn only_programs_of_windows_have_names() {
        let paths = [
            Some(r"Binaries\Win64\Game.EXE"),
            None,
            Some("/games/run.sh"),
            Some("game.exe"),
        ];

        assert_eq!(programs(paths), ["game.exe"]);
    }
}
