//! Games GOG's own installers put into `~/GOG Games`.

use std::path::{Path, PathBuf};

use serde_json::Value;
use veyvox_protocol::ActivityKind;

use super::{Folder, Game, Shop, is_same_name};
use crate::{files, processes::Process};

const PREFIX: &str = "gog-";

/// The games GOG installed.
pub(super) struct Gog {
    games: Vec<Installed>,
}

struct Installed {
    id: String,
    name: String,
    folder: Folder,
}

impl Gog {
    pub(super) fn read(home: &Path) -> Self {
        let root = home.join("GOG Games");
        let folders = files::names_in(&root).into_iter();
        let folders = folders.map(|name| (root.join(&name), name));

        Self {
            games: folders
                .filter(|(folder, _)| folder.is_dir())
                .map(|(folder, called)| {
                    let (name, id) = described(&folder);
                    Installed {
                        id: id.unwrap_or_else(|| called.clone()),
                        name: name.unwrap_or(called),
                        folder: Folder::new(folder),
                    }
                })
                .collect(),
        }
    }
}

impl Shop for Gog {
    fn game_of(&self, process: &Process) -> Option<Game> {
        let place = process.place();
        let in_folder =
            |game: &&Installed| place.as_ref().is_some_and(|place| game.folder.holds(place));
        let mut games = self.games.iter();
        // A script starts them, which is only in how it was started.
        let game = games.find(in_folder).or_else(|| {
            let mut games = self.games.iter();
            games.find(|game| game.folder.is_named_in(process.command()))
        })?;

        Some(Game {
            id: format!("{PREFIX}{}", game.id),
            name: game.name.clone(),
            kind: ActivityKind::Playing,
        })
    }

    fn id_of(&self, name: &str) -> Option<String> {
        let game = self
            .games
            .iter()
            .find(|game| is_same_name(&game.name, name))?;
        Some(format!("{PREFIX}{}", game.id))
    }

    fn pictures_of(&self, id: &str) -> Vec<PathBuf> {
        let id = id.strip_prefix(PREFIX);
        let game = self.games.iter().find(|game| Some(game.id.as_str()) == id);

        game.map_or_else(Vec::new, |game| {
            let folder = game.folder.path.join("support");
            ["icon.png", "icon_256.png", "icon_512.png"]
                .map(|name| folder.join(name))
                .into()
        })
    }
}

/// The name and the id a game has at GOG, from the file about it that comes with it.
fn described(folder: &Path) -> (Option<String>, Option<String>) {
    let about = files::names_in(folder).into_iter().find(|name| {
        let is_about = name.starts_with("goggame-");
        is_about
            && Path::new(name)
                .extension()
                .is_some_and(|ending| ending == "info")
    });
    let about = about.and_then(|name| files::json(&folder.join(name)));

    about.as_ref().map_or((None, None), description)
}

fn description(about: &Value) -> (Option<String>, Option<String>) {
    let game = about.as_array().map_or(Some(about), |games| games.first());
    let value = |key| files::said(game?.get(key)).map(str::to_owned);

    (value("name"), value("gameId"))
}

#[cfg(test)]
mod tests {
    use std::fs;

    use rstest::rstest;

    use super::*;

    #[rstest]
    #[case::one(
        r#"{"gameId": "120", "name": "Terraria", "os": "linux"}"#,
        Some("Terraria"),
        Some("120")
    )]
    #[case::list(
        r#"[{"gameId": "1", "name": "A"}, {"gameId": "2", "name": "B"}]"#,
        Some("A"),
        Some("1")
    )]
    #[case::empty("[]", None, None)]
    #[case::other(r#"{"buildId": 1}"#, None, None)]
    fn the_file_about_a_game_names_it(
        #[case] text: &str,
        #[case] name: Option<&str>,
        #[case] id: Option<&str>,
    ) {
        let about = serde_json::from_str(text).expect("JSON");

        let expected = (name.map(str::to_owned), id.map(str::to_owned));
        assert_eq!(description(&about), expected);
    }

    fn library() -> (tempfile::TempDir, Gog) {
        let home = tempfile::tempdir().expect("a folder");
        let root = home.path().join("GOG Games");
        for name in ["Terraria", "Unnamed", "Broken"] {
            fs::create_dir_all(root.join(name)).expect("a folder");
        }
        fs::write(
            root.join("Terraria/goggame-120.info"),
            r#"{"gameId": "120", "name": "Terraria!"}"#,
        )
        .expect("written");
        fs::write(root.join("Broken/goggame-1.info"), "not json").expect("written");
        fs::write(root.join("file"), "no game").expect("written");
        let gog = Gog::read(home.path());

        (home, gog)
    }

    #[test]
    fn games_have_the_name_gog_gives_them_or_that_of_their_folder() {
        let (_home, gog) = library();

        let games: Vec<_> = gog
            .games
            .iter()
            .map(|game| (&*game.id, &*game.name))
            .collect();
        assert_eq!(
            games,
            [
                ("Broken", "Broken"),
                ("120", "Terraria!"),
                ("Unnamed", "Unnamed")
            ]
        );
    }

    #[rstest]
    #[case::in_folder(Some("terraria/Terraria.bin"), None, true)]
    #[case::by_script(None, Some("Terraria/start.sh"), true)]
    #[case::next_to_it(Some("Terraria Other/game"), None, false)]
    fn a_game_is_known_by_its_folder(
        #[case] program: Option<&str>,
        #[case] script: Option<&str>,
        #[case] expected: bool,
    ) {
        let (home, gog) = library();
        let root = home.path().join("GOG Games");
        let mut process = Process::named(1, "bash").with_program("/bin/bash");
        if let Some(program) = program {
            process = process.with_program(root.join(program));
        }
        if let Some(script) = script {
            process = process.with_command(&format!("/bin/sh {}", root.join(script).display()));
        }

        let game = gog.game_of(&process).map(|game| game.id);
        assert_eq!(game.as_deref(), expected.then_some("gog-120"));
    }

    #[test]
    fn pictures_come_with_the_game() {
        let (_home, gog) = library();

        assert!(gog.pictures_of("gog-120")[0].ends_with("Terraria/support/icon.png"));
        assert_eq!(gog.pictures_of("gog-9"), [""; 0].map(PathBuf::from));
    }
}
