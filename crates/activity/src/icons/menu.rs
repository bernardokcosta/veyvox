//! Entries in the menus of a Linux desktop.

use std::path::Path;

use crate::{files, library::Places};

/// An entry is some lines. A larger file is something else.
const LARGEST: u64 = 64 * 1024;
/// A computer has some hundred entries.
const MOST: usize = 2000;

/// An entry in the menus.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Entry {
    pub(crate) name: Option<String>,
    pub(crate) icon: Option<String>,
    command: Option<String>,
    categories: Option<String>,
}

impl Entry {
    pub(crate) fn open(file: &Path) -> Option<Self> {
        files::text(file, LARGEST).map(|text| Self::read(&text))
    }

    fn read(text: &str) -> Self {
        let lines = text.lines().map(str::trim);
        let ours = lines.skip_while(|line| *line != "[Desktop Entry]").skip(1);
        let mut entry = Self::default();
        for line in ours.take_while(|line| !line.starts_with('[')) {
            let Some((name, value)) = line.split_once('=') else {
                continue;
            };
            // Names in other languages have the language after them, `Name[de]`.
            let place = match name.trim() {
                "Name" => &mut entry.name,
                "Icon" => &mut entry.icon,
                "Exec" => &mut entry.command,
                "Categories" => &mut entry.categories,
                _ => continue,
            };
            let value = Some(value.trim()).filter(|value| !value.is_empty());
            *place = place.take().or_else(|| value.map(str::to_owned));
        }

        entry
    }

    pub(crate) fn is_game(&self) -> bool {
        let categories = self.categories.as_deref().unwrap_or_default();
        categories
            .split(';')
            .any(|category| category.trim().eq_ignore_ascii_case("game"))
    }

    /// The name of the program it runs, in lower case. What only prepares its surroundings
    /// is not it: `env LANG=C /opt/game`.
    pub(crate) fn program(&self) -> Option<String> {
        let mut words = words(self.command.as_deref()?);
        let program = words.find(|word| *word != "env" && !is_setting(word))?;
        let name = Path::new(program).file_name()?;

        Some(name.to_string_lossy().to_lowercase())
    }
}

/// All entries, those of the person before those of the system.
pub(super) fn entries(places: &Places) -> impl Iterator<Item = Entry> {
    let folders = [
        places.home(".local/share/applications"),
        places.system("usr/share/applications"),
        places.system("usr/local/share/applications"),
        places.system("var/lib/flatpak/exports/share/applications"),
        places.home(".local/share/flatpak/exports/share/applications"),
    ];
    let files = folders.into_iter().flat_map(|folder| {
        let names = files::names_in(&folder).into_iter();
        names
            .filter(|name| name.ends_with(".desktop"))
            .map(move |name| folder.join(name))
    });

    files.take(MOST).filter_map(|file| Entry::open(&file))
}

/// The words of a command. One with spaces in it is in quotes.
fn words(command: &str) -> impl Iterator<Item = &str> {
    let mut rest = command;
    std::iter::from_fn(move || {
        rest = rest.trim_start();
        let (word, after) = match rest.strip_prefix('"') {
            Some(quoted) => quoted.split_once('"').unwrap_or((quoted, "")),
            None => rest.split_once(char::is_whitespace).unwrap_or((rest, "")),
        };
        rest = after;

        (!word.is_empty()).then_some(word)
    })
}

/// `NAME=value`
fn is_setting(word: &str) -> bool {
    word.split_once('=').is_some_and(|(name, _)| {
        !name.starts_with(|letter: char| letter.is_ascii_digit())
            && !name.is_empty()
            && name
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
    })
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    #[test]
    fn only_the_entry_itself_is_read() {
        let entry = Entry::read(
            "[Something]\nName=No\n[Desktop Entry]\nType=Application\nName[de]=Mein Spiel\nName=My Game\n\
             Exec=/opt/mygame/run.sh --flag\nIcon=mygame\nCategories=Strategy;Game;\n\n\
             [Desktop Action Play]\nIcon=no\nName=Play\n",
        );

        assert_eq!(entry.name.as_deref(), Some("My Game"));
        assert_eq!(entry.icon.as_deref(), Some("mygame"));
        assert_eq!(entry.program().as_deref(), Some("run.sh"));
        assert!(entry.is_game());
    }

    #[rstest]
    #[case("Categories=Game;BoardGame;", true)]
    #[case("Categories=Game", true)]
    #[case("Categories=Utility;Graphics;", false)]
    #[case("Categories=BoardGame;", false)]
    #[case("", false)]
    fn games_are_a_category(#[case] line: &str, #[case] expected: bool) {
        assert_eq!(
            Entry::read(&format!("[Desktop Entry]\n{line}\n")).is_game(),
            expected
        );
    }

    #[rstest]
    #[case("/opt/mygame/bin/MyGame %U", Some("mygame"))]
    #[case("env FOO=1 BAR=2 /opt/x/run", Some("run"))]
    #[case(r#""/opt/my game/bin/start" --flag"#, Some("start"))]
    #[case("java -jar a.jar", Some("java"))]
    #[case("", None)]
    fn an_entry_runs_a_program(#[case] command: &str, #[case] expected: Option<&str>) {
        let entry = Entry::read(&format!("[Desktop Entry]\nExec={command}\n"));

        assert_eq!(entry.program().as_deref(), expected);
    }

    #[test]
    fn a_name_only_in_another_language_is_none() {
        assert_eq!(
            Entry::read("[Desktop Entry]\nName[de]=Nur Deutsch\n"),
            Entry::default()
        );
    }
}
