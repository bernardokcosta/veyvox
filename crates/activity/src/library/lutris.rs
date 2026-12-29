//! Lutris: a file for each game, named after it.

use std::path::{Path, PathBuf};

use serde_json::Value;

use super::{
    Folder, host_path,
    launchers::{Installed, programs},
    yaml,
};
use crate::files;

const PICTURES: [&str; 2] = [
    ".local/share/icons/hicolor",
    ".var/app/net.lutris.Lutris/data/icons/hicolor",
];
const PICTURE_SIZES: [&str; 4] = ["128x128", "256x256", "64x64", "48x48"];

/// The games in a folder with Lutris' files.
pub(super) fn games(folder: &Path, home: &Path) -> impl Iterator<Item = Installed> {
    let names = files::names_in(folder).into_iter();
    names.filter_map(|name| {
        let about =
            yaml::read(&files::list(&folder.join(&name)).filter(|_| short_name(&name).is_some())?);
        game(short_name(&name)?, &about, home)
    })
}

/// `farm-story` of `farm-story-1700000000.yml`.
fn short_name(file: &str) -> Option<&str> {
    let name = file
        .strip_suffix(".yml")
        .or_else(|| file.strip_suffix(".yaml"))?;
    let (name, time) = name.rsplit_once('-')?;
    let is_time = !time.is_empty() && time.bytes().all(|byte| byte.is_ascii_digit());

    (is_time && !name.is_empty()).then_some(name)
}

fn game(short_name: &str, about: &Value, home: &Path) -> Option<Installed> {
    let how = about.get("game")?.as_object()?;
    let program = how.get("exe").and_then(Value::as_str);
    let works_in = how.get("working_dir").and_then(Value::as_str);
    let folder = works_in
        .and_then(host_path)
        .or_else(|| program.and_then(host_path).and_then(Path::parent));
    let programs = programs([program]);
    if programs.is_empty() && folder.is_none() {
        return None;
    }

    let name = files::said(about.get("name")).map(str::to_owned);
    Some(Installed {
        id: format!("lutris-{short_name}"),
        name: name.unwrap_or_else(|| in_words(short_name)),
        programs,
        folder: folder.map(|folder| Folder::new(folder.to_owned())),
        picture: files::first_file(pictures(short_name, home)),
    })
}

fn pictures(short_name: &str, home: &Path) -> impl Iterator<Item = PathBuf> {
    let name = format!("lutris_{short_name}.png");
    PICTURES.iter().flat_map(move |folder| {
        let folder = home.join(folder);
        PICTURE_SIZES.map(|size| folder.join(size).join("apps").join(&name))
    })
}

/// `Farm Story` for `farm-story`.
fn in_words(short_name: &str) -> String {
    let words = short_name.split(['-', '_']).filter(|word| !word.is_empty());
    let words: Vec<_> = words
        .map(|word| {
            let mut letters = word.chars();
            let first = letters.next().into_iter().flat_map(char::to_uppercase);
            first.chain(letters).collect::<String>()
        })
        .collect();

    words.join(" ")
}

#[cfg(test)]
mod tests {
    use std::fs;

    use rstest::rstest;

    use super::*;

    #[test]
    fn every_file_is_a_game() {
        let home = tempfile::tempdir().expect("a folder");
        let folder = home.path().join("games");
        fs::create_dir_all(&folder).expect("a folder");
        let write = |name: &str, text: &str| fs::write(folder.join(name), text).expect("written");
        write(
            "zenless-zone-zero-1700000000.yml",
            "game:\n  exe: /games/zzz/ZenlessZoneZero.exe\n  prefix: /p\nwine:\n  version: x\n",
        );
        write(
            "named-1.yml",
            "name: The Named One\ngame:\n  working_dir: /games/named\n",
        );
        write("empty-2.yml", "game:\n  prefix: /p\n");
        write("not-a-game-3.txt", "game:\n  exe: a.exe\n");
        let picture = home
            .path()
            .join(".local/share/icons/hicolor/128x128/apps/lutris_named.png");
        fs::create_dir_all(picture.parent().expect("a folder")).expect("a folder");
        fs::write(&picture, "png").expect("written");

        let games: Vec<_> = games(&folder, home.path()).collect();

        let folder_of = |game: &Installed| game.folder.as_ref().map(|folder| folder.path.clone());
        assert_eq!(games.len(), 2);
        assert_eq!(
            (&*games[0].id, &*games[0].name),
            ("lutris-named", "The Named One")
        );
        assert_eq!(folder_of(&games[0]), Some("/games/named".into()));
        assert!(
            games[0]
                .picture
                .as_ref()
                .is_some_and(|found| found.is_file())
        );
        assert_eq!(
            (&*games[1].id, &*games[1].name),
            ("lutris-zenless-zone-zero", "Zenless Zone Zero")
        );
        assert_eq!(folder_of(&games[1]), Some("/games/zzz".into()));
        assert_eq!(games[1].programs, ["zenlesszonezero.exe"]);
        assert_eq!(games[1].picture, None);
    }

    #[rstest]
    #[case("half_life-12.yaml", Some("half_life"))]
    #[case("half-life.yml", None)]
    #[case("-12.yml", None)]
    #[case("half-life-12.txt", None)]
    fn a_file_is_named_after_its_game(#[case] file: &str, #[case] expected: Option<&str>) {
        assert_eq!(short_name(file), expected);
    }

    #[test]
    fn a_short_name_is_written_in_words() {
        assert_eq!(in_words("half_life--two"), "Half Life Two");
    }
}
