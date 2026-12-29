//! Reading files of other programs, which can be anything: what is too large, no file or
//! gone by now is not there.

use std::{
    fs::{self, File},
    io::Read,
    path::{Path, PathBuf},
};

use serde_json::Value;

/// More than any list of games of another program.
const LONGEST_LIST: u64 = 8 * 1024 * 1024;

pub(crate) fn bytes(path: &Path, most: u64) -> Option<Vec<u8>> {
    // Looked at before it is opened: opening a pipe would wait for who writes to it.
    let about = fs::metadata(path).ok()?;
    if !about.is_file() || about.len() == 0 || about.len() > most {
        return None;
    }

    let mut bytes = Vec::with_capacity(usize::try_from(about.len()).ok()?);
    // It can have grown since.
    File::open(path)
        .ok()?
        .take(most)
        .read_to_end(&mut bytes)
        .ok()?;
    Some(bytes)
}

pub(crate) fn text(path: &Path, most: u64) -> Option<String> {
    let bytes = bytes(path, most)?;
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

pub(crate) fn list(path: &Path) -> Option<String> {
    text(path, LONGEST_LIST)
}

pub(crate) fn json(path: &Path) -> Option<Value> {
    serde_json::from_str(&list(path)?).ok()
}

/// What is in a folder, by name. Names that are no text are left out.
pub(crate) fn names_in(folder: &Path) -> Vec<String> {
    let entries = fs::read_dir(folder).into_iter().flatten();
    let mut names: Vec<_> = entries
        .filter_map(|entry| entry.ok()?.file_name().into_string().ok())
        .collect();
    names.sort_unstable();

    names
}

/// The first of these files that is there.
pub(crate) fn first_file(files: impl IntoIterator<Item = PathBuf>) -> Option<PathBuf> {
    files.into_iter().find(|file| file.is_file())
}

/// Text that says something, without space around it.
pub(crate) fn said(value: Option<&Value>) -> Option<&str> {
    let text = value?.as_str()?.trim();
    (!text.is_empty()).then_some(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_files_of_a_sensible_size_are_read() {
        let folder = tempfile::tempdir().expect("a folder");
        let file = folder.path().join("file");
        fs::write(&file, "12345").expect("written");
        let empty = folder.path().join("empty");
        fs::write(&empty, "").expect("written");

        assert_eq!(bytes(&file, 5).as_deref(), Some(&b"12345"[..]));
        assert_eq!(bytes(&file, 4), None, "too large");
        assert_eq!(bytes(&empty, 4), None);
        assert_eq!(bytes(folder.path(), 4), None, "a folder");
        assert_eq!(bytes(&folder.path().join("gone"), 4), None);
    }
}
