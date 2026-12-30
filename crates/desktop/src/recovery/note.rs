//! A short note about a failure, for whoever helps. It stays on this computer.

use std::{
    env::consts::{ARCH, OS},
    fs, io,
    panic::{self, PanicHookInfo},
    path::{Path, PathBuf},
    thread,
    time::Duration,
};

use serde::{Deserialize, Serialize};
use veyvox_client::reports::{CRASHED_AT, crash_place};

const NAME: &str = "crash.json";
/// An older one is about something else.
const RECENT: Duration = Duration::from_mins(10);
/// Nothing in a note is longer.
const LONGEST: usize = 200;

/// Where and when it was. What the app was working on is not in here: a message of an error
/// can have the text of somebody's message, an address or a token in it, so none is kept
/// that was put together while the app ran.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Note {
    version: String,
    system: String,
    at_ms: u64,
    thread: String,
    /// The line of the source code.
    place: String,
    /// What the source code says about it, if that is the same for everybody.
    text: Option<String>,
}

impl Note {
    fn of(failure: &PanicHookInfo<'_>) -> Self {
        let place = failure
            .location()
            .map(|it| format!("{}:{}", shorten(it.file()), it.line()));
        Self {
            version: env!("CARGO_PKG_VERSION").to_owned(),
            system: format!("{OS} {ARCH}"),
            at_ms: super::now_ms(),
            thread: cut(thread::current().name().unwrap_or("unnamed")),
            place: cut(&place.unwrap_or_default()),
            // The other kind of text is a `String`, which was put together.
            text: failure
                .payload()
                .downcast_ref::<&'static str>()
                .map(|it| cut(it)),
        }
    }
}

/// Writes a note about every failure from now on.
pub(crate) fn keep_notes(folder: &Path) {
    let file = path(folder);
    let told = folder.join(format!("{CRASHED_AT}.json"));
    let usual = panic::take_hook();
    panic::set_hook(Box::new(move |failure| {
        // Directly: whoever else writes may be what failed.
        if let Err(error) = write(&file, &Note::of(failure)) {
            tracing::error!(%error, "nobody will know why the app failed");
        }
        if let Some(it) = failure.location() {
            let place = crash_place(it.file(), it.line(), it.column());
            // Best effort: it is only for whoever runs the server.
            let _ = fs::write(&told, format!("\"{place}\""));
        }
        usual(failure);
    }));
}

fn path(folder: &Path) -> PathBuf {
    folder.join(NAME)
}

fn write(file: &Path, note: &Note) -> io::Result<()> {
    fs::write(file, serde_json::to_vec(note)?)
}

/// What the last failure was, in a line, if it was a moment ago.
pub(crate) fn last(folder: &Path, now_ms: u64) -> Option<String> {
    let note: Note = serde_json::from_slice(&fs::read(path(folder)).ok()?).ok()?;
    if Duration::from_millis(note.at_ms.abs_diff(now_ms)) > RECENT {
        return None;
    }
    let text = note.text.map(|text| format!(": {text}"));
    Some(format!(
        "{} {} {}{}",
        note.system,
        note.thread,
        note.place,
        text.unwrap_or_default()
    ))
}

/// The part of a path that is the same for everybody. What is before it says where somebody
/// built the app.
fn shorten(file: &str) -> String {
    const SOURCES: &str = "src";
    let parts: Vec<&str> = file.split(['/', '\\']).collect();
    let sources = parts.iter().rposition(|part| *part == SOURCES);
    let first = match sources {
        Some(sources) => sources.saturating_sub(1),
        None => parts.len() - 1,
    };
    parts[first..].join("/")
}

fn cut(text: &str) -> String {
    text.chars().take(LONGEST).collect()
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    #[rstest]
    #[case("crates/ui/src/app.rs", "ui/src/app.rs")]
    #[case(
        r"C:\Users\alice\.cargo\registry\src\index-1\winit-0.31.0\src\window.rs",
        "winit-0.31.0/src/window.rs"
    )]
    #[case("/home/alice/build.rs", "build.rs")]
    fn a_note_does_not_say_who_built_the_app(#[case] file: &str, #[case] expected: &str) {
        assert_eq!(shorten(file), expected);
    }

    #[test]
    fn a_note_has_only_words_of_the_source_code() {
        let folder = tempfile::tempdir().unwrap();
        keep_notes(folder.path());
        let message = "a message of alice";

        let fixed = thread::Builder::new().name("one".to_owned());
        let failed = fixed.spawn(|| panic!("always the same")).unwrap().join();
        assert!(failed.is_err());
        let note = last(folder.path(), super::super::now_ms()).unwrap();
        assert!(note.contains("one desktop/src/recovery/note.rs:"));
        assert!(note.ends_with(": always the same"));

        let put_together = thread::spawn(move || panic!("cannot read {message}"));
        assert!(put_together.join().is_err());
        let written = fs::read_to_string(path(folder.path())).unwrap();
        assert!(written.contains("\"text\":null"));
        assert!(!written.contains("alice"));
        drop(panic::take_hook());
    }

    #[test]
    fn an_old_note_is_about_something_else() {
        let folder = tempfile::tempdir().unwrap();
        assert_eq!(last(folder.path(), 0), None);
        let note = Note {
            version: "1.0.0".to_owned(),
            system: "windows x86_64".to_owned(),
            at_ms: 0,
            thread: "main".to_owned(),
            place: "ui/src/app.rs:1".to_owned(),
            text: None,
        };
        write(&path(folder.path()), &note).unwrap();
        let line = "windows x86_64 main ui/src/app.rs:1".to_owned();
        assert_eq!(last(folder.path(), 0), Some(line));
        assert_eq!(last(folder.path(), 601_000), None);
        fs::write(path(folder.path()), "damaged").unwrap();
        assert_eq!(last(folder.path(), 0), None);
    }
}
