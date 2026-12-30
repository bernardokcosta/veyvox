//! Pictures of games.
//!
//! They come from this computer, from the places its desktop takes them from, and no other
//! service is asked. Who shows one uploads it to the server of the person.

mod bitmap;
mod executable;
pub(crate) mod menu;
mod shelf;

use std::path::{Path, PathBuf};

use crate::{
    files,
    library::{Library, Places},
    processes::Process,
};
use menu::Entry;
pub(crate) use shelf::{Picture, Shelf};

/// The most bytes of a picture: the server takes no more.
const LARGEST: u64 = 512 * 1024;
/// The folders of a theme with pictures of a size, the largest first.
pub(crate) const SIZES: [&str; 11] = [
    "512x512", "384x384", "256x256", "192x192", "128x128", "96x96", "64x64", "48x48", "32x32",
    "24x24", "16x16",
];
/// What a picture next to a program can be called.
const NAMES: [&str; 6] = [
    ".DirIcon",
    "icon.png",
    "Icon.png",
    "icon_256.png",
    "logo.png",
    "cover.png",
];

/// A game a picture is wanted for.
#[derive(Debug, Clone, Default)]
pub(crate) struct Wanted {
    /// Its id if it was recognized, or nothing for a game somebody only named.
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) process: Option<Process>,
}

/// Finds a picture of a game: a PNG, JPEG or WebP. The most certain place comes first.
pub(crate) fn find(wanted: &Wanted, places: &Places) -> Option<Vec<u8>> {
    let library = Library::read(places);
    let process = wanted.process.as_ref();
    // A game that is known by its program can still be one a shop installed.
    let pictures = |id: &str| library.pictures_of(id).find_map(|file| picture(&file));

    pictures(&wanted.id)
        .or_else(|| pictures(&library.id_of(&wanted.name, process)?))
        .or_else(|| process.and_then(of_windows_program))
        .or_else(|| next_to(process?.program.as_deref()?))
        .or_else(|| in_menu(wanted, places))
}

/// Reads a file if it is a picture everybody can see.
fn picture(file: &Path) -> Option<Vec<u8>> {
    files::bytes(file, LARGEST).filter(|bytes| is_picture(bytes))
}

fn is_picture(bytes: &[u8]) -> bool {
    bytes.starts_with(b"\x89PNG\r\n\x1a\n")
        || bytes.starts_with(b"\xff\xd8\xff")
        || (bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP"))
}

/// The picture inside of a program of Windows, on Windows or under Wine.
fn of_windows_program(process: &Process) -> Option<Vec<u8>> {
    let itself = process
        .program
        .as_deref()
        .filter(|program| is_windows_program(program));
    let largest = usize::try_from(LARGEST).ok()?;
    if let Some(icon) = itself.and_then(|program| executable::icon(program, largest)) {
        return Some(icon);
    }

    let wine = process.wine.as_ref()?;
    let folder = wine.folder.as_deref()?;
    let names = files::names_in(folder);
    wine.programs.iter().find_map(|program| {
        let is_it = |name: &&String| name.to_lowercase() == program.to_lowercase();
        // The name as it is before one in another letter case.
        let name = names.iter().find(|name| *name == program);
        let name = name.or_else(|| names.iter().find(is_it))?;
        let program = folder.join(name);
        is_windows_program(&program)
            .then(|| executable::icon(&program, largest))
            .flatten()
    })
}

fn is_windows_program(path: &Path) -> bool {
    path.extension()
        .is_some_and(|ending| ending.eq_ignore_ascii_case("exe"))
}

/// A picture beside a program or up to two folders above it: a packed program is unpacked
/// with its picture at the top and the program in `usr/bin`.
///
/// Not on Windows, where programs have theirs inside and folders above are of other things.
fn next_to(program: &Path) -> Option<Vec<u8>> {
    if cfg!(windows) {
        return None;
    }

    let own = program.with_extension("png");
    let own = own.file_name().filter(|_| program.extension().is_some());
    program.ancestors().skip(1).take(3).find_map(|folder| {
        let own = own.map(|name| folder.join(name));
        let named = NAMES.iter().map(|name| folder.join(name));
        own.into_iter().chain(named).find_map(|file| picture(&file))
    })
}

/// The picture of an entry in the menus that runs the same program or has the same name.
fn in_menu(wanted: &Wanted, places: &Places) -> Option<Vec<u8>> {
    if cfg!(not(target_os = "linux")) {
        return None;
    }

    let program = wanted
        .process
        .as_ref()
        .and_then(|process| process.program.as_deref()?.file_name());
    let program = program.map(|name| name.to_string_lossy().to_lowercase());
    // Two games that Java runs have nothing else in common.
    let program = program.filter(|name| !runs_others(name));
    let name = wanted.name.trim().to_lowercase();

    menu::entries(places).find_map(|entry| {
        let is_program = program.is_some() && entry.program() == program;
        let is_named = entry
            .name
            .as_ref()
            .is_some_and(|entry| entry.to_lowercase() == name);
        let mut files = (is_program || is_named).then(|| pictures_of(&entry, places))?;
        files.find_map(|file| picture(&file))
    })
}

fn pictures_of(entry: &Entry, places: &Places) -> Box<dyn Iterator<Item = PathBuf>> {
    let Some(icon) = &entry.icon else {
        return Box::new(std::iter::empty());
    };
    if icon.starts_with('/') {
        return Box::new(std::iter::once(PathBuf::from(icon)));
    }

    // A name from a theme, which some give with its ending.
    let name = format!("{}.png", icon.strip_suffix(".png").unwrap_or(icon));
    let themes = [
        places.system("usr/share/icons"),
        places.home(".local/share/icons"),
        places.system("var/lib/flatpak/exports/share/icons"),
        places.home(".local/share/flatpak/exports/share/icons"),
    ];
    let single = places.system("usr/share/pixmaps").join(&name);
    let sized = themes.into_iter().flat_map(move |theme| {
        let theme = theme.join("hicolor");
        SIZES.map(|size| theme.join(size).join("apps").join(&name))
    });

    Box::new(sized.chain(std::iter::once(single)))
}

/// Programs that run games and are none: that an entry in the menus runs the same one says
/// nothing.
fn runs_others(program: &str) -> bool {
    const WHOLE: [&str; 25] = [
        "java",
        "javaw",
        "mono",
        "dotnet",
        "node",
        "nodejs",
        "electron",
        "ruby",
        "perl",
        "lua",
        "luajit",
        "love",
        "sh",
        "bash",
        "dash",
        "zsh",
        "env",
        "flatpak",
        "bwrap",
        "steam",
        "reaper",
        "proton",
        "gamescope",
        "gamemoderun",
        "mangohud",
    ];
    const STARTS: [&str; 5] = [
        "python",
        "wine",
        "ld-linux",
        "pressure-vessel",
        "steam-runtime",
    ];

    WHOLE.contains(&program) || STARTS.iter().any(|start| program.starts_with(start))
}

#[cfg(test)]
mod tests {
    use std::fs;

    use rstest::rstest;

    use super::*;
    use crate::processes::Wine;

    const PNG: &[u8] = b"\x89PNG\r\n\x1a\nrest of a png";
    const JPEG: &[u8] = b"\xff\xd8\xff\xe0rest of a jpg";

    /// A computer with only what a test puts on it.
    struct Computer {
        _folder: tempfile::TempDir,
        real: PathBuf,
        places: Places,
    }

    impl Computer {
        fn new() -> Self {
            let folder = tempfile::tempdir().expect("a folder");
            // On macOS the folder for such things is behind a link.
            let real = folder.path().canonicalize().expect("a folder");
            let places = Places {
                home: real.join("home"),
                system: real.join("system"),
            };

            Self {
                _folder: folder,
                real,
                places,
            }
        }

        fn path(&self, name: &str) -> PathBuf {
            self.real.join(name)
        }

        fn write(&self, name: &str, bytes: impl AsRef<[u8]>) -> PathBuf {
            let file = self.path(name);
            fs::create_dir_all(file.parent().expect("a folder")).expect("a folder");
            fs::write(&file, bytes).expect("written");
            file
        }

        fn find(&self, id: &str, name: &str, process: Option<Process>) -> Option<Vec<u8>> {
            let wanted = Wanted {
                id: id.to_owned(),
                name: name.to_owned(),
                process,
            };
            find(&wanted, &self.places)
        }

        fn install_with_steam(&self, app: u32, name: &str) {
            let steam = "home/.local/share/Steam";
            let about = format!(
                "\"appid\" \"{app}\" \"name\" \"{name}\" \"installdir\" \"{name}\" \"StateFlags\" \"4\""
            );
            self.write(&format!("{steam}/steamapps/appmanifest_{app}.acf"), about);
            self.write(
                &format!("{steam}/appcache/librarycache/{app}_icon.jpg"),
                JPEG,
            );
        }
    }

    fn runs(program: impl Into<PathBuf>) -> Process {
        Process::named(1, "game").with_program(program)
    }

    #[rstest]
    #[case::png(PNG, true)]
    #[case::jpeg(JPEG, true)]
    #[case::webp(b"RIFF\x24\0\0\0WEBPVP8 data", true)]
    #[case::text(b"just text, no picture at all", false)]
    #[case::sound(b"RIFF\x24\0\0\0WAVEfmt ", false)]
    #[case::short(&[0; 4], false)]
    fn pictures_are_known_by_how_they_begin(#[case] bytes: &[u8], #[case] expected: bool) {
        assert_eq!(is_picture(bytes), expected);
    }

    #[rstest]
    #[case::icon("1234_icon.jpg", JPEG, true)]
    #[case::cover("1234/library_600x900.jpg", JPEG, true)]
    #[case::no_picture("1234_icon.jpg", b"text", false)]
    fn steam_has_pictures_of_its_games(
        #[case] file: &str,
        #[case] bytes: &[u8],
        #[case] expected: bool,
    ) {
        let computer = Computer::new();
        computer.write(
            &format!("home/.local/share/Steam/appcache/librarycache/{file}"),
            bytes,
        );

        let found = computer.find("steam-1234", "A", None);
        assert_eq!(found.as_deref(), expected.then_some(bytes));
    }

    #[test]
    fn a_game_of_a_shop_is_found_by_its_name_or_program() {
        let computer = Computer::new();
        computer.install_with_steam(1_245_620, "ELDEN RING");
        computer.install_with_steam(70, "Half-Life");

        let by_name = computer.find("elden-ring", "Elden Ring", None);
        assert_eq!(by_name.as_deref(), Some(JPEG));
        let program = computer.path("home/.local/share/Steam/steamapps/common/Half-Life/hl.sh");
        assert_eq!(
            computer
                .find("half-life", "HL", Some(runs(program)))
                .as_deref(),
            Some(JPEG)
        );
        assert_eq!(computer.find("", "Another", None), None);
    }

    #[test]
    fn games_of_other_shops_have_pictures() {
        let computer = Computer::new();
        computer.write(
            "home/GOG Games/Sky/goggame-12.info",
            r#"{"name": "Sky", "gameId": "12"}"#,
        );
        computer.write("home/GOG Games/Sky/support/icon.png", PNG);
        let lutris = "home/.config/lutris/games/farm-1.yml";
        computer.write(lutris, "name: Farm\ngame:\n  working_dir: /games/farm\n");
        computer.write(
            "home/.local/share/icons/hicolor/128x128/apps/lutris_farm.png",
            JPEG,
        );

        assert_eq!(computer.find("gog-12", "Sky", None).as_deref(), Some(PNG));
        assert_eq!(
            computer.find("lutris-farm", "Farm", None).as_deref(),
            Some(JPEG)
        );
        assert_eq!(computer.find("", "farm", None).as_deref(), Some(JPEG));
    }

    fn windows_program(png: &[u8]) -> Vec<u8> {
        executable::testing::program(&[(1, png)], Some(&[(256, 32, 1)]))
    }

    #[rstest]
    #[case::exact("Real.exe", &["Launcher.exe", "Real.exe"], true)]
    #[case::other_letter_case("Stardew Valley.exe", &["stardew valley.EXE"], true)]
    #[case::outside("../outside.exe", &["../outside.exe", r"..\outside.exe"], false)]
    #[case::unknown("Real.exe", &["Other.exe"], false)]
    fn a_program_under_wine_brings_its_picture(
        #[case] file: &str,
        #[case] programs: &[&str],
        #[case] expected: bool,
    ) {
        let computer = Computer::new();
        let folder = computer.path("games/G");
        fs::create_dir_all(&folder).expect("a folder");
        computer.write(&format!("games/G/{file}"), windows_program(PNG));
        let process = Process::named(1, "wine64-preloader").with_wine(Wine {
            programs: programs.iter().map(|name| (*name).to_owned()).collect(),
            folder: Some(folder),
        });

        let found = computer.find("a", "A", Some(process));
        assert_eq!(found.as_deref(), expected.then_some(PNG));
    }

    #[test]
    fn a_program_of_windows_brings_its_picture() {
        let computer = Computer::new();
        let program = computer.write("games/Game.EXE", windows_program(PNG));
        let broken = computer.write("games/Broken.exe", "MZ nope");

        assert_eq!(
            computer.find("a", "A", Some(runs(program))).as_deref(),
            Some(PNG)
        );
        assert_eq!(computer.find("b", "B", Some(runs(broken))), None);
    }

    #[cfg(not(windows))]
    #[test]
    fn an_unpacked_program_has_its_picture_at_the_top() {
        let computer = Computer::new();
        let program = computer.write("mount/usr/bin/osu!", PNG);
        assert_eq!(
            computer.find("", "osu!", Some(runs(&program))),
            None,
            "not the program itself"
        );

        // Too large to be one, and not even read.
        let large = fs::File::create(computer.path("mount/.DirIcon")).expect("a file");
        large.set_len(LARGEST + 1).expect("made longer");
        computer.write("mount/icon.png", PNG);
        assert_eq!(
            computer.find("", "osu!", Some(runs(program))).as_deref(),
            Some(PNG)
        );
    }

    #[cfg(target_os = "linux")]
    #[rstest]
    #[case::same_program(
        "/opt/mygame/bin/mygame",
        "Other",
        "My Game",
        "/opt/mygame/run/mygame",
        true
    )]
    #[case::same_name(
        "/usr/lib/jvm/java-21/bin/java",
        "Minecraft",
        "Minecraft",
        "java -jar a.jar",
        true
    )]
    #[case::same_host(
        "/usr/lib/jvm/java-21/bin/java",
        "Minecraft",
        "Downloads",
        "java -jar a.jar",
        false
    )]
    #[case::similar_program(
        "/opt/mygame/bin/mygame",
        "My Game",
        "Other",
        "/opt/mygame-editor",
        false
    )]
    fn an_entry_in_the_menu_has_a_picture(
        #[case] program: &str,
        #[case] name: &str,
        #[case] entry: &str,
        #[case] runs_program: &str,
        #[case] expected: bool,
    ) {
        let computer = Computer::new();
        computer.write(
            "home/.local/share/applications/a.desktop",
            format!("[Desktop Entry]\nName={entry}\nExec={runs_program}\nIcon=a\n"),
        );
        computer.write("home/.local/share/icons/hicolor/128x128/apps/a.png", PNG);

        let found = computer.find("", name, Some(runs(program)));
        assert_eq!(found.as_deref(), expected.then_some(PNG));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn an_entry_can_say_where_its_picture_is() {
        let computer = Computer::new();
        let icon = computer.write("elsewhere/a.png", PNG);
        computer.write(
            "system/usr/share/applications/a.desktop",
            format!(
                "[Desktop Entry]\nName=My Game\nExec=/x\nIcon={}\n",
                icon.display()
            ),
        );

        assert_eq!(computer.find("", "my game", None).as_deref(), Some(PNG));
    }
}
