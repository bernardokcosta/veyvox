//! Whether OBS Studio or Streamlabs streams at the moment, which only their logs say.

use std::{
    fs::{self, File},
    io::{Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    time::{Duration, SystemTime},
};

/// A log that was written before this is not of a program that runs.
const OLDEST: Duration = Duration::from_hours(24);
/// How much of the end of a log is read. What matters is what was written last.
const READ: u64 = 1024 * 1024;

const STARTED: [&str; 2] = ["==== Streaming Start =", "Stream output started"];
const STOPPED: [&str; 2] = ["==== Streaming Stop =", "Stream output stopped"];

/// Whether one of the programs with a log on this computer streams.
pub(crate) fn is_on() -> bool {
    folders()
        .iter()
        .any(|folder| is_on_in(folder, SystemTime::now()))
}

fn folders() -> Vec<PathBuf> {
    let home = std::env::home_dir().unwrap_or_default();
    let settings = if cfg!(windows) {
        let settings = std::env::var_os("APPDATA").map(PathBuf::from);
        vec![settings.unwrap_or_else(|| home.join("AppData/Roaming"))]
    } else if cfg!(target_os = "macos") {
        vec![home.join("Library/Application Support")]
    } else {
        let settings = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from);
        let flatpak = home.join(".var/app/com.obsproject.Studio/config");
        vec![settings.unwrap_or_else(|| home.join(".config")), flatpak]
    };

    let logs = ["obs-studio/logs", "slobs-client/node-obs/logs"];
    settings
        .iter()
        .flat_map(|settings| logs.map(|logs| settings.join(logs)))
        .collect()
}

fn is_on_in(folder: &Path, now: SystemTime) -> bool {
    let last = last_log(folder)
        .filter(|(written, _)| now.duration_since(*written).unwrap_or_default() < OLDEST);

    last.and_then(|(_, log)| end_of(&log))
        .is_some_and(|text| says_on(&text))
}

/// The log that was written last, and when.
fn last_log(folder: &Path) -> Option<(SystemTime, PathBuf)> {
    let files = fs::read_dir(folder).ok()?.filter_map(|entry| {
        let entry = entry.ok()?;
        let path = entry.path();
        let ending = path.extension()?;
        let written = entry.metadata().ok()?.modified().ok()?;
        (ending == "txt" || ending == "log").then_some((written, path))
    });

    files.max()
}

fn end_of(log: &Path) -> Option<String> {
    let mut log = File::open(log).ok()?;
    let length = log.metadata().ok()?.len();
    log.seek(SeekFrom::Start(length.saturating_sub(READ)))
        .ok()?;
    let mut end = Vec::new();
    log.take(READ).read_to_end(&mut end).ok()?;

    Some(String::from_utf8_lossy(&end).into_owned())
}

fn says_on(log: &str) -> bool {
    let last = |words: [&str; 2]| words.iter().filter_map(|words| log.rfind(words)).max();

    last(STARTED).is_some_and(|started| last(STOPPED).is_none_or(|stopped| started > stopped))
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    const START: &str = "12:01:00.000: ==== Streaming Start ======\n";
    const STOP: &str = "12:30:00.000: ==== Streaming Stop =======\n";

    #[rstest]
    #[case::idle("12:00:00.001: Loaded scenes and sources.\n", false)]
    #[case::started(START, true)]
    #[case::stopped(&[START, STOP].concat(), false)]
    #[case::started_again(&[START, STOP, START].concat(), true)]
    #[case::other_words("Stream output started\n", true)]
    #[case::other_words_stopped("Stream output started\nStream output stopped\n", false)]
    fn the_last_words_of_the_log_count(#[case] log: &str, #[case] expected: bool) {
        assert_eq!(says_on(log), expected);
    }

    #[test]
    fn only_the_newest_log_counts_and_only_for_a_day() {
        let folder = tempfile::tempdir().expect("a folder");
        let now = SystemTime::now();
        let write = |name: &str, text: &str, age: Duration| {
            let file = File::create(folder.path().join(name)).expect("a file");
            fs::write(folder.path().join(name), text).expect("written");
            file.set_modified(now - age).expect("a time");
        };
        let hour = Duration::from_secs(3600);

        assert!(!is_on_in(folder.path(), now), "no logs");
        write("old.txt", STOP, 2 * hour);
        write("new.log", START, hour);
        write("newest.json", STOP, Duration::ZERO);
        assert!(is_on_in(folder.path(), now));
        assert!(!is_on_in(folder.path(), now + 24 * hour));
    }

    #[test]
    fn only_the_end_of_a_long_log_is_read() {
        let folder = tempfile::tempdir().expect("a folder");
        let filler = "a line that says nothing\n".repeat(50_000);
        fs::write(folder.path().join("a.txt"), [START, &filler].concat()).expect("written");
        assert!(!is_on_in(folder.path(), SystemTime::now()), "too long ago");

        fs::write(folder.path().join("a.txt"), [&filler, START].concat()).expect("written");
        assert!(is_on_in(folder.path(), SystemTime::now()));
    }
}
