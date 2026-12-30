//! Steam: its libraries, what is installed in them, and the pictures it keeps.

use std::path::{Path, PathBuf};

use veyvox_protocol::ActivityKind;

use super::{Folder, Game, Shop, is_same_name};
use crate::{files, processes::Process};

const PREFIX: &str = "steam-";
/// Steam itself, a Flatpak and a Snap. The first is a link to the second.
const ROOTS: [&str; 4] = [
    ".steam/steam",
    ".local/share/Steam",
    ".var/app/com.valvesoftware.Steam/.local/share/Steam",
    "snap/steam/common/.local/share/Steam",
];
/// Bit of the state of an app that is there completely.
const INSTALLED: u64 = 4;

/// The games Steam installed.
pub(super) struct Steam {
    roots: Vec<PathBuf>,
    games: Vec<Installed>,
}

struct Installed {
    app: u64,
    name: String,
    folder: Folder,
}

impl Steam {
    pub(super) fn read(home: &Path) -> Self {
        let roots = unique(ROOTS.iter().map(|root| home.join(root)));
        let mut games = Vec::<Installed>::new();
        for library in unique(roots.iter().flat_map(|root| libraries(root))) {
            for game in installed(&library.join("steamapps")) {
                if !games.iter().any(|known| known.app == game.app) {
                    games.push(game);
                }
            }
        }

        Self { roots, games }
    }

    /// The game Steam starts with a command. It is the only process of a game for Windows
    /// that says which game it is.
    fn started(&self, command: &str) -> Option<&Installed> {
        let mut words = command.split_whitespace();
        words.find(|word| *word == "steamlaunch")?;
        let app = words.next()?.strip_prefix("appid=")?.parse::<u64>().ok()?;

        self.games.iter().find(|game| game.app == app)
    }
}

impl Shop for Steam {
    fn game_of(&self, process: &Process) -> Option<Game> {
        let in_folder = || {
            let place = process.place()?;
            self.games.iter().find(|game| game.folder.holds(&place))
        };
        let game = self.started(process.command()).or_else(in_folder)?;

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
        let app = id
            .strip_prefix(PREFIX)
            .and_then(|app| app.parse::<u64>().ok());
        let Some(app) = app else {
            return Vec::new();
        };

        self.roots
            .iter()
            .flat_map(|root| {
                let cache = root.join("appcache").join("librarycache");
                [
                    cache.join(format!("{app}_icon.jpg")),
                    cache.join(format!("{app}/library_600x900.jpg")),
                    cache.join(format!("{app}/header.jpg")),
                    cache.join(format!("{app}.jpg")),
                ]
            })
            .collect()
    }
}

/// Those that are there, each once however many links lead to it.
fn unique(folders: impl Iterator<Item = PathBuf>) -> Vec<PathBuf> {
    let mut found = Vec::new();
    for folder in folders.filter_map(|folder| folder.canonicalize().ok()) {
        if !found.contains(&folder) {
            found.push(folder);
        }
    }

    found
}

/// The folders Steam installs games in, of which one can be on another disk.
fn libraries(root: &Path) -> Vec<PathBuf> {
    let list = files::list(&root.join("steamapps").join("libraryfolders.vdf"));
    let mut folders = library_paths(&list.unwrap_or_default());
    // Without a list there is only this one.
    folders.push(root.to_owned());

    folders
}

fn library_paths(list: &str) -> Vec<PathBuf> {
    values(list, "path").map(PathBuf::from).collect()
}

fn installed(apps: &Path) -> impl Iterator<Item = Installed> {
    let names = files::names_in(apps).into_iter();
    let manifests = names
        .filter(|name| name.starts_with("appmanifest_"))
        .filter(|name| {
            Path::new(name)
                .extension()
                .is_some_and(|ending| ending == "acf")
        });

    manifests.filter_map(|name| {
        let app = Manifest::read(&files::list(&apps.join(name))?)?;
        app.is_game().then(|| Installed {
            app: app.id,
            name: app.name,
            folder: Folder::new(apps.join("common").join(app.folder)),
        })
    })
}

/// What Steam keeps about an app.
#[derive(Debug, PartialEq, Eq)]
struct Manifest {
    id: u64,
    name: String,
    folder: String,
    is_whole: bool,
}

impl Manifest {
    fn read(text: &str) -> Option<Self> {
        let value = |key| values(text, key).next().filter(|value| !value.is_empty());

        Some(Self {
            id: value("appid")?.parse().ok().filter(|id| *id > 0)?,
            name: value("name")?,
            folder: value("installdir")?,
            is_whole: value("StateFlags")?.parse::<u64>().ok()? & INSTALLED != 0,
        })
    }

    /// Steam installs what games need to run like games.
    fn is_game(&self) -> bool {
        let name = self.name.trim().to_lowercase();
        let folder = self.folder.trim().to_lowercase();
        let is_tool = [
            "steam linux runtime",
            "proton",
            "steamworks common redistributables",
        ]
        .iter()
        .any(|tool| starts_with_word(&name, tool))
            || folder.starts_with("steamlinuxruntime")
            || folder == "steamworks shared"
            || starts_with_word(&folder, "proton");

        self.is_whole && !is_tool
    }
}

fn starts_with_word(text: &str, word: &str) -> bool {
    let rest = text.strip_prefix(word).map(|rest| rest.chars().next());
    rest.is_some_and(|next| next.is_none_or(|next| !next.is_alphanumeric() && next != '_'))
}

/// The values with a name in one of Steam's files: `"name" "value"`.
fn values<'a>(text: &'a str, name: &str) -> impl Iterator<Item = String> + use<'a> {
    let name = format!("\"{name}\"");
    let mut rest = text;

    std::iter::from_fn(move || {
        loop {
            let (_, after) = rest.split_once(name.as_str())?;
            rest = after;
            if let Some(quoted) = after.trim_start().strip_prefix('"')
                && let Some(value) = quoted_value(quoted)
            {
                return Some(value);
            }
        }
    })
}

/// The text up to the closing quote. `\` makes the letter after it part of the text.
fn quoted_value(text: &str) -> Option<String> {
    let mut value = String::new();
    let mut letters = text.chars();
    loop {
        match letters.next()? {
            '"' => return Some(value),
            '\\' => value.push(letters.next()?),
            letter => value.push(letter),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use rstest::rstest;

    use super::*;

    fn manifest(app: &str, name: &str, folder: &str, state: &str) -> String {
        format!(
            "\"AppState\"\n{{\n  \"appid\"  \"{app}\"\n  \"Universe\" \"1\"\n  \"name\"  \"{name}\"\n  \
             \"StateFlags\" \"{state}\"\n  \"installdir\" \"{folder}\"\n}}\n"
        )
    }

    fn write(path: &Path, text: &str) {
        fs::create_dir_all(path.parent().expect("a folder")).expect("a folder");
        fs::write(path, text).expect("written");
    }

    /// Installs an app into a library.
    fn install(library: &Path, app: u32, name: &str, state: &str) {
        let file = library
            .join("steamapps")
            .join(format!("appmanifest_{app}.acf"));
        write(&file, &manifest(&app.to_string(), name, name, state));
    }

    fn list_libraries(root: &Path, libraries: &[&Path]) {
        let entries = libraries.iter().enumerate().map(|(at, path)| {
            let path = path.to_string_lossy().replace('\\', r"\\");
            format!("\"{at}\"\n{{\n \"path\" \"{path}\"\n \"label\" \"\"\n}}\n")
        });
        let list = format!("\"libraryfolders\"\n{{\n{}}}", entries.collect::<String>());
        write(&root.join("steamapps").join("libraryfolders.vdf"), &list);
    }

    fn in_folder(folder: &Path) -> Process {
        Process::named(1, "game").with_program(folder.join("Bin").join("game"))
    }

    #[test]
    fn libraries_are_listed_with_their_paths() {
        let list = r#"
"libraryfolders"
{
  "0" { "path"  "/home/alice/.local/share/Steam"  "label" "" "contentid" "1234" }
  "1" { "path"  "/mnt/games/Steam Library"  "label" "path" }
  "2" { "path"  "D:\\Steam" }
}"#;

        let expected = [
            "/home/alice/.local/share/Steam",
            "/mnt/games/Steam Library",
            r"D:\Steam",
        ];
        assert_eq!(library_paths(list), expected.map(PathBuf::from));
        assert_eq!(library_paths("\"foo\"\n{\n}"), [""; 0].map(PathBuf::from));
    }

    #[rstest]
    #[case::whole("4", true)]
    #[case::whole_with_an_update("6", true)]
    #[case::to_install("2", false)]
    #[case::installing("1026", false)]
    fn an_app_is_installed_when_steam_says_so(#[case] state: &str, #[case] expected: bool) {
        let read = Manifest::read(&manifest("424242", "Sonic & Racing", "Sonic Racing", state));

        let expected = Manifest {
            id: 424_242,
            name: "Sonic & Racing".to_owned(),
            folder: "Sonic Racing".to_owned(),
            is_whole: expected,
        };
        assert_eq!(read, Some(expected));
    }

    #[rstest]
    #[case::empty(String::new())]
    #[case::no_number(manifest("nope", "A", "a", "4"))]
    #[case::zero(manifest("0", "A", "a", "4"))]
    #[case::no_folder(manifest("1", "A", "", "4"))]
    #[case::no_state(manifest("1", "A", "a", "X"))]
    #[case::cut_off(r#""appid" "1" "name" "A"#.to_owned())]
    fn broken_manifests_are_none(#[case] text: String) {
        assert_eq!(Manifest::read(&text), None);
    }

    #[test]
    fn quotes_in_names_are_kept() {
        let read = Manifest::read(&manifest("1", r#"Crysis\" Warhead"#, "d", "4"));

        assert_eq!(read.expect("a manifest").name, "Crysis\" Warhead");
    }

    #[rstest]
    #[case("Steam Linux Runtime 3.0 (sniper)", "SteamLinuxRuntime_sniper", false)]
    #[case("Proton 9.0 (Beta)", "Proton 9.0", false)]
    #[case("Proton Experimental", "Proton - Experimental", false)]
    #[case("Steamworks Common Redistributables", "Steamworks Shared", false)]
    #[case("ELDEN RING", "ELDEN RING", true)]
    #[case("Protonmail Simulator", "Protonmail Simulator", true)]
    #[case("Steam Hunters", "SteamHunters", true)]
    fn what_games_need_is_no_game(#[case] name: &str, #[case] folder: &str, #[case] game: bool) {
        let manifest = Manifest::read(&manifest("1", name, folder, "4")).expect("a manifest");

        assert_eq!(manifest.is_game(), game);
    }

    #[test]
    fn games_of_all_libraries_are_known_by_their_folder() {
        let home = tempfile::tempdir().expect("a folder");
        // On macOS the folder for such things is behind a link.
        let real = home.path().canonicalize().expect("a folder");
        let root = real.join(".local/share/Steam");
        let other = real.join("disk").join("Steam Library");
        install(&root, 440, "Team Fortress 2", "4");
        install(&other, 570, "Dota 2", "4");
        install(&other, 20, "Downloading", "1026");
        install(&other, 1_628_350, "Steam Linux Runtime 3.0 (sniper)", "4");
        list_libraries(&root, &[&root, &other, Path::new("/unplugged/disk")]);

        let steam = Steam::read(home.path());

        let found = |library: &Path, name: &str| {
            let folder = library.join("steamapps").join("common").join(name);
            steam
                .game_of(&in_folder(&folder))
                .map(|game| (game.id, game.name))
        };
        let game = |id: &str, name: &str| Some((id.to_owned(), name.to_owned()));
        assert_eq!(
            found(&root, "Team Fortress 2"),
            game("steam-440", "Team Fortress 2")
        );
        assert_eq!(
            found(&root, "team fortress 2"),
            game("steam-440", "Team Fortress 2")
        );
        assert_eq!(found(&other, "Dota 2"), game("steam-570", "Dota 2"));
        assert_eq!(found(&root, "Team Fortress 2 Beta"), None);
        assert_eq!(found(&other, "Downloading"), None);
        assert_eq!(found(&other, "Steam Linux Runtime 3.0 (sniper)"), None);
        assert_eq!(steam.game_of(&Process::named(1, "game")), None);
        assert_eq!(steam.id_of("dota 2").as_deref(), Some("steam-570"));
    }

    #[test]
    fn without_steam_there_are_no_games() {
        let home = tempfile::tempdir().expect("a folder");
        let steam = Steam::read(home.path());

        assert!(steam.games.is_empty() && steam.roots.is_empty());
        assert_eq!(steam.pictures_of("steam-1"), [""; 0].map(PathBuf::from));
    }

    #[cfg(unix)]
    #[test]
    fn a_link_to_steam_is_not_a_second_one() {
        let home = tempfile::tempdir().expect("a folder");
        let root = home.path().join(".local/share/Steam");
        install(&root, 440, "Team Fortress 2", "4");
        fs::create_dir(home.path().join(".steam")).expect("a folder");
        std::os::unix::fs::symlink(&root, home.path().join(".steam/steam")).expect("a link");

        let steam = Steam::read(home.path());
        assert_eq!((steam.roots.len(), steam.games.len()), (1, 1));
    }

    #[rstest]
    #[case::for_windows(
        "/s/ubuntu12_32/reaper SteamLaunch AppId=1245620 -- /lib/SteamLinuxRuntime_sniper/_v2-entry-point \
         --verb=waitforexitandrun -- /lib/Proton 9.0/proton waitforexitandrun /lib/ELDEN RING/eldenring.exe",
        Some("ELDEN RING")
    )]
    #[case::native(
        "/x/reaper SteamLaunch AppId=70 -- /lib/Half-Life/hl.sh",
        Some("Half-Life")
    )]
    #[case::steam("/usr/bin/steam", None)]
    #[case::unknown("/x/reaper SteamLaunch AppId=999 -- /x", None)]
    #[case::only_the_start("/x/reaper SteamLaunch AppId=7 -- /x", None)]
    #[case::no_number("/x/reaper SteamLaunch AppId=70abc -- /x", None)]
    #[case::other_word("echo NotSteamLaunch AppId=70", None)]
    fn what_steam_starts_names_the_game(#[case] command: &str, #[case] expected: Option<&str>) {
        let home = tempfile::tempdir().expect("a folder");
        let root = home.path().join(".local/share/Steam");
        install(&root, 1_245_620, "ELDEN RING", "4");
        install(&root, 70, "Half-Life", "4");

        let process = Process::named(1, "reaper").with_command(command);
        let game = Steam::read(home.path()).game_of(&process);
        assert_eq!(game.map(|game| game.name).as_deref(), expected);
    }
}
