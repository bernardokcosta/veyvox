//! The games that are installed on this computer, from the programs that installed them.
//!
//! They keep lists of their own, which are only read. What such a list says that is not
//! understood yields no game and no error: the player can still name the program.

mod bottles;
mod flatpak;
mod folder;
mod gog;
mod heroic;
mod launchers;
mod lutris;
mod steam;
mod yaml;

use std::path::{Path, PathBuf};

use veyvox_protocol::ActivityKind;

use crate::processes::Process;

pub(crate) use folder::{Folder, key};

/// A game or another program that people may see somebody use.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Game {
    /// Unique among all games: it begins with where it is from.
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) kind: ActivityKind,
}

/// A program that installs games.
pub(crate) trait Shop: Send + Sync {
    /// The game a process belongs to.
    fn game_of(&self, process: &Process) -> Option<Game>;

    /// The id of the game with this name, in any letter case.
    fn id_of(&self, name: &str) -> Option<String>;

    /// Where a picture of a game can be, the best first. None for games of others.
    fn pictures_of(&self, id: &str) -> Vec<PathBuf>;
}

/// Where the folders of a computer begin.
#[derive(Debug, Clone)]
pub(crate) struct Places {
    /// The folder of who uses the computer.
    pub(crate) home: PathBuf,
    /// Where the folders of the system are.
    pub(crate) system: PathBuf,
}

impl Places {
    /// Those of this computer.
    pub(crate) fn here() -> Option<Self> {
        Some(Self {
            home: std::env::home_dir()?,
            system: PathBuf::from("/"),
        })
    }

    pub(crate) fn home(&self, inside: &str) -> PathBuf {
        self.home.join(inside)
    }

    pub(crate) fn system(&self, inside: &str) -> PathBuf {
        self.system.join(inside)
    }
}

/// All installed games.
#[derive(Default)]
pub(crate) struct Library {
    shops: Vec<Box<dyn Shop>>,
}

impl Library {
    /// Reads the lists of all shops. Takes some milliseconds with hundreds of games.
    pub(crate) fn read(places: &Places) -> Self {
        Self::of(vec![
            Box::new(steam::Steam::read(&places.home)),
            Box::new(flatpak::Flatpak::read(places)),
            Box::new(gog::Gog::read(&places.home)),
            Box::new(launchers::Launchers::read(&places.home)),
        ])
    }

    pub(crate) fn of(shops: Vec<Box<dyn Shop>>) -> Self {
        Self { shops }
    }

    /// The games of each shop that run, the shops in turn.
    pub(crate) fn running<'a>(
        &self,
        processes: &'a [Process],
    ) -> impl Iterator<Item = (Game, &'a Process)> {
        self.shops.iter().flat_map(move |shop| {
            processes
                .iter()
                .filter_map(move |process| Some((shop.game_of(process)?, process)))
        })
    }

    /// The id of an installed game: by what runs, which is exact, or else by its name.
    pub(crate) fn id_of(&self, name: &str, process: Option<&Process>) -> Option<String> {
        let by_process =
            process.and_then(|process| self.shops.iter().find_map(|shop| shop.game_of(process)));

        by_process.map(|game| game.id).or_else(|| {
            let name = name.trim();
            let mut shops = self.shops.iter().filter(|_| !name.is_empty());
            shops.find_map(|shop| shop.id_of(name))
        })
    }

    pub(crate) fn pictures_of(&self, id: &str) -> impl Iterator<Item = PathBuf> {
        self.shops.iter().flat_map(move |shop| shop.pictures_of(id))
    }
}

fn is_same_name(one: &str, other: &str) -> bool {
    one.trim().to_lowercase() == other.trim().to_lowercase()
}

/// A path that says where something is on this computer. One of Windows does not: Wine
/// has its own drives.
fn host_path(path: &str) -> Option<&Path> {
    let has_drive = path.as_bytes().get(1) == Some(&b':');
    let path = Path::new(path);

    (path.has_root() && !has_drive).then_some(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_game_is_found_by_what_runs_before_its_name() {
        let home = tempfile::tempdir().expect("a folder");
        let games = home.path().join("GOG Games");
        for name in ["Farm", "Space"] {
            std::fs::create_dir_all(games.join(name)).expect("a folder");
        }
        let library = Library::read(&Places {
            home: home.path().to_owned(),
            system: home.path().join("system"),
        });

        let farm = Process::named(1, "game").with_program(games.join("Farm").join("game"));
        assert_eq!(
            library.id_of("Space", Some(&farm)).as_deref(),
            Some("gog-Farm")
        );
        assert_eq!(library.id_of(" space ", None).as_deref(), Some("gog-Space"));
        assert_eq!(library.id_of("Other", None), None);
        assert_eq!(library.id_of(" ", None), None);
    }

    #[test]
    fn paths_of_windows_say_nothing_about_this_computer() {
        assert_eq!(host_path("/games/farm"), Some(Path::new("/games/farm")));
        assert_eq!(host_path(r"C:\GOG Games\Farm"), None);
        assert_eq!(host_path("Farm.exe"), None);
    }
}
