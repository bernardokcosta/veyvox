//! Games that are Flatpaks. What says that one is a game is its entry in the menus.

use std::path::{Path, PathBuf};

use veyvox_protocol::ActivityKind;

use super::{Folder, Game, Places, Shop, is_same_name};
use crate::{
    files,
    icons::{SIZES, menu::Entry},
    processes::Process,
};

const PREFIX: &str = "flatpak-";
/// Programs that install games are in the same category as games.
const LAUNCHERS: [&str; 6] = ["steam", "lutris", "bottles", "heroic", "itch", "prism"];

/// The games that are Flatpaks.
pub(super) struct Flatpak {
    /// Where Flatpaks are installed for one person and for all.
    roots: Vec<PathBuf>,
    games: Vec<Installed>,
}

struct Installed {
    app: String,
    name: String,
    files: Folder,
}

impl Flatpak {
    pub(super) fn read(places: &Places) -> Self {
        let roots = vec![
            places.home(".local/share/flatpak"),
            places.system("var/lib/flatpak"),
        ];
        let mut games = Vec::<Installed>::new();
        for game in roots.iter().flat_map(|root| installed(root)) {
            if !games.iter().any(|known| known.app == game.app) {
                games.push(game);
            }
        }

        Self { roots, games }
    }
}

impl Shop for Flatpak {
    fn game_of(&self, process: &Process) -> Option<Game> {
        let place = process.place()?;
        let game = self.games.iter().find(|game| game.files.holds(&place))?;

        Some(Game {
            id: format!("{PREFIX}{}", game.app),
            name: game.name.clone(),
            kind: ActivityKind::Playing,
        })
    }

    fn id_of(&self, name: &str) -> Option<String> {
        let game = self
            .games
            .iter()
            .find(|game| is_same_name(&game.name, name))?;
        Some(format!("{PREFIX}{}", game.app))
    }

    fn pictures_of(&self, id: &str) -> Vec<PathBuf> {
        let Some(app) = id.strip_prefix(PREFIX) else {
            return Vec::new();
        };
        let own = self.games.iter().find(|game| game.app == app);
        let own = own.and_then(|game| Some(game.files.path.parent()?.join("export")));
        let shared = self.roots.iter().map(|root| root.join("exports"));

        own.into_iter()
            .chain(shared)
            .flat_map(|exported| {
                let icons = exported.join("share").join("icons").join("hicolor");
                SIZES.map(|size| icons.join(size).join("apps").join(format!("{app}.png")))
            })
            .collect()
    }
}

fn installed(root: &Path) -> impl Iterator<Item = Installed> {
    let apps = root.join("app");
    let menu = root.join("exports").join("share").join("applications");
    let names = files::names_in(&apps).into_iter();

    names
        .filter(|app| !is_launcher(app))
        .filter_map(move |app| {
            let entry = Entry::open(&menu.join(format!("{app}.desktop")))?;
            let files = files_of(&apps.join(&app)).filter(|_| entry.is_game())?;

            Some(Installed {
                app,
                name: entry.name?,
                files: Folder::new(files),
            })
        })
}

fn is_launcher(app: &str) -> bool {
    let app = app.to_lowercase();
    LAUNCHERS.iter().any(|launcher| app.contains(launcher))
}

/// The files of an app: `<kind of processor>/<branch>/active/files`.
fn files_of(app: &Path) -> Option<PathBuf> {
    let folders = files::names_in(app).into_iter().map(|name| app.join(name));
    let branches = folders.flat_map(|folder| {
        let names = files::names_in(&folder).into_iter();
        names.map(move |name| folder.join(name))
    });
    let mut files = branches.map(|branch| branch.join("active").join("files"));

    // Processes tell where `active` leads.
    files.find_map(|files| files.canonicalize().ok())
}

#[cfg(test)]
mod tests {
    use std::fs;

    use rstest::rstest;

    use super::*;

    fn add(root: &Path, app: &str, categories: &str) {
        let files = root
            .join("app")
            .join(app)
            .join("x86_64/stable/active/files/bin");
        fs::create_dir_all(files).expect("a folder");
        let menu = root.join("exports/share/applications");
        fs::create_dir_all(&menu).expect("a folder");
        let entry =
            format!("[Desktop Entry]\nType=Application\nName={app}\nCategories={categories};\n");
        fs::write(menu.join(format!("{app}.desktop")), entry).expect("written");
    }

    fn places(folder: &Path) -> Places {
        Places {
            home: folder.join("home"),
            system: folder.join("system"),
        }
    }

    #[test]
    fn games_are_known_by_their_files() {
        let folder = tempfile::tempdir().expect("a folder");
        let places = places(folder.path());
        let own = places.home(".local/share/flatpak");
        let shared = places.system("var/lib/flatpak");
        add(&own, "org.example.chess", "Game;BoardGame");
        add(&own, "org.example.paint", "Graphics");
        add(&own, "net.lutris.Lutris", "Game");
        add(&shared, "org.example.chess", "Game");
        add(&shared, "org.example.golf", "game");
        fs::create_dir_all(own.join("app/org.example.hidden/x86_64/stable/active/files"))
            .expect("a folder");

        let flatpak = Flatpak::read(&places);

        let names: Vec<_> = flatpak.games.iter().map(|game| game.app.as_str()).collect();
        assert_eq!(names, ["org.example.chess", "org.example.golf"]);
        let running = |root: &Path, app: &str| {
            let files = root
                .join("app")
                .join(app)
                .join("x86_64/stable/active/files");
            let files = files.canonicalize().unwrap_or(files);
            let process = Process::named(1, "run").with_program(files.join("bin/run"));
            flatpak.game_of(&process).map(|game| game.id)
        };
        assert_eq!(
            running(&own, "org.example.chess").as_deref(),
            Some("flatpak-org.example.chess")
        );
        assert_eq!(running(&own, "org.example.chess2"), None);
        assert_eq!(running(&own, "org.example.paint"), None);
        assert_eq!(flatpak.game_of(&Process::named(1, "run")), None);
    }

    #[rstest]
    #[case("com.valvesoftware.Steam", true)]
    #[case("com.usebottles.bottles", true)]
    #[case("com.heroicgameslauncher.hgl", true)]
    #[case("io.itch.itch", true)]
    #[case("org.prismlauncher.PrismLauncher", true)]
    #[case("com.endlessnetwork.superchess", false)]
    fn programs_that_install_games_are_none(#[case] app: &str, #[case] expected: bool) {
        assert_eq!(is_launcher(app), expected);
    }

    #[test]
    fn the_picture_an_app_brings_comes_first() {
        let folder = tempfile::tempdir().expect("a folder");
        let places = places(folder.path());
        add(
            &places.home(".local/share/flatpak"),
            "org.example.chess",
            "Game",
        );

        let pictures = Flatpak::read(&places).pictures_of("flatpak-org.example.chess");

        let first = "active/export/share/icons/hicolor/512x512/apps/org.example.chess.png";
        assert!(pictures[0].ends_with(first), "{:?}", pictures[0]);
        assert_eq!(pictures.len(), 3 * SIZES.len());
        assert_eq!(Flatpak::read(&places).pictures_of("steam-1").len(), 0);
    }
}
