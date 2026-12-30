//! A file in the folder of what starts with the desktop.

use std::{
    env, fs, io,
    path::{Path, PathBuf},
};

use super::is_boxed;
use crate::{
    autostart::{AutostartError, Entry, HIDDEN},
    identity::Identity,
};

/// The name of the file before the app was renamed.
const OLD_FILE: &str = "backspace-fork.desktop";
/// Where the package for Debian puts the app, and where it did before.
const DEBIAN: &str = "/opt/Veyvox/veyvox";
const OLD_DEBIAN: [&str; 2] = [
    "/opt/Backspace Fork/Backspace Fork",
    "/opt/Veyvox/Backspace Fork",
];

pub(crate) struct Entries {
    file: PathBuf,
    old_file: Option<PathBuf>,
    name: String,
    program: PathBuf,
}

impl Entries {
    pub(crate) fn new(identity: &Identity) -> Option<Self> {
        if is_boxed() {
            return None;
        }
        let is_path = |it: &PathBuf| it.is_absolute();
        let config = env::var_os("XDG_CONFIG_HOME").map(PathBuf::from);
        let config = config.filter(is_path).or_else(|| {
            let home = env::home_dir().filter(is_path)?;
            Some(home.join(".config"))
        })?;
        // An AppImage runs from a place that is another one each time.
        let image = env::var_os("APPIMAGE").map(PathBuf::from).filter(is_path);
        let program = image.or_else(|| env::current_exe().ok())?;
        Some(Self::at(&config, identity, program))
    }

    fn at(config: &Path, identity: &Identity, program: PathBuf) -> Self {
        let folder = config.join("autostart");
        let name = identity.name.to_lowercase().replace(' ', "-");
        Self {
            file: folder.join(format!("{name}.desktop")),
            old_file: identity.is_real.then(|| folder.join(OLD_FILE)),
            name: identity.name.clone(),
            program,
        }
    }

    pub(crate) fn read(&self) -> Entry {
        let entry = fs::read_to_string(&self.file).unwrap_or_default();
        if !is_on(&entry) {
            return Entry::default();
        }
        let is_hidden = exec(&entry).is_some_and(|line| line.trim_end().ends_with(HIDDEN));
        Entry {
            is_on: true,
            is_hidden: Some(is_hidden),
        }
    }

    pub(crate) fn write(&self, is_on: bool, is_hidden: bool) -> Result<(), AutostartError> {
        let result = if is_on {
            entry(&self.name, &self.program, is_hidden)
                .ok_or_else(|| io::Error::other("the app is at a place that cannot be written"))
                .and_then(|entry| {
                    if let Some(folder) = self.file.parent() {
                        fs::create_dir_all(folder)?;
                    }
                    fs::write(&self.file, entry)
                })
        } else {
            gone(fs::remove_file(&self.file))
        };
        result.map_err(AutostartError::new)
    }

    pub(crate) fn renew(&self) {
        if let Err(error) = self.rename() {
            tracing::warn!(%error, "the entry of an older version stays");
        }
        let entry = fs::read_to_string(&self.file).unwrap_or_default();
        let program = exec(&entry).as_deref().and_then(program_of);
        let has_moved = program.is_some_and(|old| is_the_same_moved(&old, &self.program));
        if is_on(&entry)
            && has_moved
            && let Err(error) = self.write(true, self.read().is_hidden.unwrap_or_default())
        {
            tracing::warn!(%error, "the entry leads to where the app was");
        }
    }

    /// Unchanged, so that one that somebody turned off stays off.
    fn rename(&self) -> io::Result<()> {
        let Some(old) = self.old_file.as_deref().filter(|it| it.exists()) else {
            return Ok(());
        };
        if self.file.exists() {
            // Two entries would start the app twice, and the switch only knows one.
            fs::remove_file(old)
        } else {
            fs::rename(old, &self.file)
        }
    }
}

fn gone(result: io::Result<()>) -> io::Result<()> {
    match result {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        result => result,
    }
}

/// Desktops turn an entry off with one of two lines.
fn is_on(entry: &str) -> bool {
    let is_off = |line: &str| {
        let line = line.replace(' ', "").to_ascii_lowercase();
        line == "hidden=true" || line == "x-gnome-autostart-enabled=false"
    };
    exec(entry).as_deref().and_then(program_of).is_some() && !entry.lines().any(is_off)
}

/// The line that starts the program, without what a file of this kind adds to it.
fn exec(entry: &str) -> Option<String> {
    let line = entry
        .lines()
        .find_map(|it| it.trim().strip_prefix("Exec="))?;
    let mut text = String::new();
    let mut letters = line.chars();
    while let Some(letter) = letters.next() {
        let letter = if letter == '\\' {
            match letters.next()? {
                's' => ' ',
                't' => '\t',
                'r' => '\r',
                'n' => '\n',
                other => other,
            }
        } else {
            letter
        };
        text.push(letter);
    }
    Some(text).filter(|it| !it.is_empty())
}

/// The program that a line starts.
fn program_of(line: &str) -> Option<PathBuf> {
    let Some(quoted) = line.strip_prefix('"') else {
        return line.split(' ').next().map(PathBuf::from);
    };
    let mut program = String::new();
    let mut letters = quoted.chars();
    loop {
        match letters.next()? {
            '"' => break,
            '\\' => program.push(letters.next()?),
            letter => program.push(letter),
        }
    }
    let program = program.replace("%%", "%");
    (!program.is_empty()).then(|| program.into())
}

/// Only what is the app without doubt is changed: somebody may start something else there.
fn is_the_same_moved(old: &Path, new: &Path) -> bool {
    let is_image = |path: &Path| {
        let name = path
            .file_name()
            .and_then(|it| it.to_str())
            .unwrap_or_default();
        let is_ours = ["Veyvox", "Backspace-Fork", "Backspace Fork"]
            .iter()
            .filter_map(|start| name.strip_prefix(start))
            .any(|rest| rest.starts_with(['-', ' ', '.']));
        is_ours && name.ends_with(".AppImage")
    };
    let is_package = new == Path::new(DEBIAN) && OLD_DEBIAN.iter().any(|it| old == Path::new(it));
    old != new && (is_package || (is_image(old) && is_image(new)))
}

/// What the file says. `None` for a place that it cannot name.
fn entry(name: &str, program: &Path, is_hidden: bool) -> Option<String> {
    let program = program
        .to_str()
        .filter(|it| !it.contains(char::is_control))?;
    // The desktop reads the line once as part of a file, and once more as a command.
    let mut quoted = String::new();
    for letter in program.replace('%', "%%").chars() {
        if matches!(letter, '"' | '`' | '$' | '\\') {
            quoted.push('\\');
        }
        quoted.push(letter);
    }
    let quoted = quoted.replace('\\', "\\\\");
    let hidden = if is_hidden { " --hidden" } else { "" };
    Some(format!(
        "[Desktop Entry]\nType=Application\nName={name}\nExec=\"{quoted}\"{hidden}\n\
         X-GNOME-Autostart-enabled=true\n"
    ))
}

#[cfg(test)]
mod tests {
    use rstest::rstest;
    use tempfile::TempDir;

    use super::*;

    fn entries(program: &str) -> (TempDir, Entries) {
        let config = tempfile::tempdir().unwrap();
        let entries = Entries::at(config.path(), &Identity::real(), program.into());
        (config, entries)
    }

    fn write(file: &Path, text: &str) {
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, text).unwrap();
    }

    const fn on(is_hidden: bool) -> Entry {
        Entry {
            is_on: true,
            is_hidden: Some(is_hidden),
        }
    }

    #[test]
    fn it_is_off_until_somebody_turns_it_on() {
        let (_config, entries) = entries("/opt/Veyvox/veyvox");
        assert_eq!(entries.read(), Entry::default());

        entries.write(true, true).unwrap();
        assert_eq!(entries.read(), on(true));
        entries.write(true, false).unwrap();
        assert_eq!(entries.read(), on(false));
        entries.write(false, false).unwrap();
        entries.write(false, false).unwrap();
        assert_eq!(entries.read(), Entry::default());
    }

    #[rstest]
    #[case("/opt/Veyvox/veyvox")]
    #[case("/home/a b/100%/Veyvox $HOME `x` \"y\" \\ z.AppImage")]
    fn the_place_of_the_app_is_read_as_it_was_written(#[case] program: &str) {
        let entry = entry("Veyvox", Path::new(program), true).unwrap();

        let line = exec(&entry).unwrap();

        assert_eq!(program_of(&line), Some(program.into()));
        assert!(line.ends_with(" --hidden"));
    }

    #[test]
    fn a_place_with_a_line_break_is_refused() {
        assert_eq!(entry("Veyvox", Path::new("/a\nExec=b"), false), None);
    }

    #[rstest]
    #[case("Hidden=true")]
    #[case("Hidden = True")]
    #[case("X-GNOME-Autostart-enabled=false")]
    fn what_the_desktop_turned_off_is_off(#[case] line: &str) {
        let (_config, entries) = entries("/opt/Veyvox/veyvox");
        write(&entries.file, &format!("Exec=/opt/Veyvox/veyvox\n{line}\n"));

        assert!(!entries.read().is_on);
    }

    #[test]
    fn the_file_of_the_old_name_gets_the_new_one_and_stays_as_it_was() {
        let (_config, entries) = entries("/opt/Veyvox/veyvox");
        let old = entries.old_file.clone().unwrap();
        write(&old, "Exec=/somewhere/else\nHidden=true\n");

        entries.renew();

        assert!(!old.exists());
        assert!(
            fs::read_to_string(&entries.file)
                .unwrap()
                .contains("Hidden=true")
        );
    }

    #[rstest]
    #[case("/a/Veyvox-1.18.0.AppImage", "/a/Veyvox-2.0.0.AppImage", true)]
    #[case("/a/Backspace-Fork-1.16.0.AppImage", "/a/Veyvox-2.0.0.AppImage", true)]
    #[case("/opt/Backspace Fork/Backspace Fork", DEBIAN, true)]
    #[case("/a/other.AppImage", "/a/Veyvox-2.0.0.AppImage", false)]
    #[case("/a/Veyvoxen.AppImage", "/a/Veyvox-2.0.0.AppImage", false)]
    #[case("/usr/bin/veyvox", DEBIAN, false)]
    fn an_entry_follows_the_app_and_nothing_else(
        #[case] old: &str,
        #[case] new: &str,
        #[case] follows: bool,
    ) {
        let (_config, entries) = entries(new);
        write(
            &entries.file,
            &entry("Veyvox", Path::new(old), true).unwrap(),
        );

        entries.renew();

        let line = exec(&fs::read_to_string(&entries.file).unwrap()).unwrap();
        let expected = if follows { new } else { old };
        assert_eq!(program_of(&line), Some(expected.into()));
        assert_eq!(entries.read(), on(true));
    }
}
