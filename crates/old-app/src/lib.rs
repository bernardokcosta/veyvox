//! What the apps kept before they were written in Rust, when each was a browser of its own.
//!
//! Their folders are only read here, never changed: whoever goes back to the old app of a
//! computer finds it as it was. Nothing of what is in there is ever logged, as the session is among it.

mod leveldb;

use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};

use serde_json::Value;
use url::Url;

pub use self::leveldb::LevelDbError;

/// What Chromium puts before each text that it keeps: one or two bytes for each letter.
const NARROW: u8 = 1;
const WIDE: u8 = 0;
/// Where a profile of Chromium has what pages keep.
const PAGES: &str = "Local Storage/leveldb";

/// Why nothing can be taken over. It never says what was there.
#[derive(Debug, thiserror::Error)]
pub enum OldAppError {
    /// No old app was ever used here, or it never got as far as a server.
    #[error("there is no old app with a server")]
    Missing,
    /// What the pages kept cannot be read.
    #[error("what the old app kept cannot be read: {0}")]
    Unreadable(#[from] LevelDbError),
}

/// What there is to take over. It has no `Debug`, so that nobody logs it.
#[derive(Default)]
pub struct OldApp {
    /// The address of the server.
    pub server: String,
    /// What its pages kept in `localStorage`.
    pub pages: BTreeMap<String, String>,
    /// The language that was chosen outside of the pages.
    pub language: Option<String>,
    /// Whether a start with the computer opened no window.
    pub starts_hidden: Option<bool>,
    /// Whether the desktop was asked for keys on Wayland.
    pub has_desktop_keys: bool,
}

impl OldApp {
    /// Reads what the app for computers kept: the first of these folders that somebody used
    /// with a server.
    ///
    /// # Errors
    ///
    /// [`OldAppError`] if there is none, or if it cannot be read.
    pub fn read(folders: &[PathBuf]) -> Result<Self, OldAppError> {
        let used = folders.iter().find_map(|folder| {
            let server = json(&folder.join("instance-url.json"))?;
            let server = Url::parse(server.get("url")?.as_str()?).ok()?;
            Some((folder, server))
        });
        let (folder, server) = used.ok_or(OldAppError::Missing)?;
        let pages = leveldb::read(&folder.join(PAGES))?;
        let own = json(&folder.join("language.json"));
        let autostart = json(&folder.join("auto-launch.json"));
        let shortcuts = json(&folder.join("global-shortcuts.json"));
        Ok(Self {
            pages: kept(&server, pages),
            language: own.and_then(|it| Some(it.get("language")?.as_str()?.to_owned())),
            starts_hidden: autostart.and_then(|it| it.get("startMinimized")?.as_bool()),
            has_desktop_keys: shortcuts
                .is_some_and(|it| it.get("registered") == Some(&Value::Bool(true))),
            server: server.origin().ascii_serialization(),
        })
    }

    /// Reads what the app for Android kept, whose pages were in a `WebView`. Android has the
    /// address of the server elsewhere.
    ///
    /// # Errors
    ///
    /// [`OldAppError`] if that is no address, or if the pages kept nothing that can be read.
    pub fn of_phone(web_view: &Path, server: &str) -> Result<Self, OldAppError> {
        let server = Url::parse(server).map_err(|_| OldAppError::Missing)?;
        let kept_there = web_view.join("Default").join(PAGES);
        if !kept_there.is_dir() {
            return Err(OldAppError::Missing);
        }
        Ok(Self {
            pages: kept(&server, leveldb::read(&kept_there)?),
            server: server.origin().ascii_serialization(),
            ..Self::default()
        })
    }
}

/// What the pages of one server kept. `localStorage` has a key for each server and name:
/// `_https://example.com`, a zero, and the name.
fn kept(server: &Url, all: BTreeMap<Vec<u8>, Vec<u8>>) -> BTreeMap<String, String> {
    let start = format!("_{}\0", server.origin().ascii_serialization());
    let own = all.into_iter().filter_map(|(key, value)| {
        let name = key.strip_prefix(start.as_bytes())?;
        Some((unpacked(name)?, unpacked(&value)?))
    });
    own.collect()
}

/// A text as Chromium keeps it.
fn unpacked(text: &[u8]) -> Option<String> {
    match text.split_first()? {
        // The first 256 letters of Unicode have the same numbers.
        (&NARROW, letters) => Some(letters.iter().copied().map(char::from).collect()),
        (&WIDE, letters) => {
            let (pairs, rest) = letters.as_chunks::<2>();
            let units: Vec<u16> = pairs.iter().copied().map(u16::from_le_bytes).collect();
            rest.is_empty().then(|| String::from_utf16_lossy(&units))
        }
        _ => None,
    }
}

fn json(path: &Path) -> Option<Value> {
    serde_json::from_slice(&fs::read(path).ok()?).ok()
}

#[cfg(test)]
mod tests;
