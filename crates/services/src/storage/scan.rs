//! Which files there are and which of them something shows.

use std::{
    cmp::Reverse,
    collections::{BTreeMap, HashMap},
    fs, io,
    path::Path,
    time::UNIX_EPOCH,
};

use serde::Serialize;
use veyvox_protocol::admin::{FileKind, StorageKind};
use veyvox_store::rusqlite::{self, Connection};

/// Every value in the database that can name a file. One statement, so that it is one
/// moment of the database: a file that goes from an attachment to a profile meanwhile
/// is seen at one of both. `?1` is since when uploads count that nobody sent.
const SHOWN: &str = "\
    SELECT filename FROM attachments WHERE message_id IS NOT NULL OR created_at >= ?1 \
    UNION ALL SELECT thumbnail_filename FROM attachments \
        WHERE thumbnail_filename IS NOT NULL AND (message_id IS NOT NULL OR created_at >= ?1) \
    UNION ALL SELECT filename FROM soundboard_sounds \
    UNION ALL SELECT filename FROM bookmark_attachments WHERE filename IS NOT NULL \
    UNION ALL SELECT thumbnail_filename FROM bookmark_attachments WHERE thumbnail_filename IS NOT NULL \
    UNION ALL SELECT avatar FROM users WHERE avatar IS NOT NULL \
    UNION ALL SELECT banner FROM users WHERE banner IS NOT NULL \
    UNION ALL SELECT icon FROM spaces WHERE icon IS NOT NULL \
    UNION ALL SELECT banner FROM spaces WHERE banner IS NOT NULL \
    UNION ALL SELECT icon FROM dm_channels WHERE icon IS NOT NULL \
    UNION ALL SELECT avatar FROM webhooks WHERE avatar IS NOT NULL \
    UNION ALL SELECT avatar FROM webhook_messages WHERE avatar IS NOT NULL";

/// A file in the directory of uploads.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StoredFile {
    /// Its name.
    pub filename: String,
    /// In bytes.
    pub size: u64,
    /// In milliseconds since 1970.
    pub modified_at: i64,
}

impl StoredFile {
    /// The file with this name, if it is one.
    pub(super) fn find(directory: &Path, filename: String) -> io::Result<Option<Self>> {
        let metadata = match fs::symlink_metadata(directory.join(&filename)) {
            Ok(metadata) => metadata,
            // Somebody deleted it just now.
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error),
        };
        let modified_at = metadata
            .modified()?
            .duration_since(UNIX_EPOCH)
            .ok()
            .and_then(|at| i64::try_from(at.as_millis()).ok())
            .unwrap_or_default();

        Ok(metadata.is_file().then_some(Self {
            filename,
            size: metadata.len(),
            modified_at,
        }))
    }
}

/// The files directly in a directory. There are none if it does not exist.
pub(super) fn files_in(directory: &Path) -> io::Result<Vec<StoredFile>> {
    let entries = match fs::read_dir(directory) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error),
    };

    let mut files = Vec::new();
    for entry in entries {
        // Nothing here makes names that are no text.
        let Ok(name) = entry?.file_name().into_string() else {
            continue;
        };
        files.extend(StoredFile::find(directory, name)?);
    }
    Ok(files)
}

/// Those of the files that nothing shows, if they have been there since `before`.
pub(super) fn unshown(
    connection: &Connection,
    files: Vec<StoredFile>,
    before: i64,
    loose_since: i64,
) -> rusqlite::Result<Vec<StoredFile>> {
    let mut left: HashMap<String, StoredFile> = files
        .into_iter()
        .filter(|file| file.modified_at < before)
        .map(|file| (file.filename.clone(), file))
        .collect();
    if left.is_empty() {
        return Ok(Vec::new());
    }

    let mut statement = connection.prepare_cached(SHOWN)?;
    let mut rows = statement.query([loose_since])?;
    while let Some(row) = rows.next()? {
        let value = row.get_ref(0)?.as_str()?;
        // Old values have a path before the name.
        left.remove(value.rsplit('/').next().unwrap_or(value));
    }
    Ok(left.into_values().collect())
}

/// How many files these are, and their size.
pub(super) fn sum(files: &[StoredFile]) -> (u64, u64) {
    files
        .iter()
        .fold((0, 0), |(count, size), file| (count + 1, size + file.size))
}

/// How many files there are of each kind, the largest kind first.
pub(super) fn by_kind(files: &[StoredFile]) -> Vec<StorageKind> {
    let mut kinds: BTreeMap<FileKind, (u64, u64)> = BTreeMap::new();
    for file in files {
        let (count, size) = kinds.entry(kind_of(&file.filename)).or_default();
        *count += 1;
        *size += file.size;
    }

    let mut kinds: Vec<_> = kinds
        .into_iter()
        .map(|(kind, (count, size))| StorageKind { kind, count, size })
        .collect();
    kinds.sort_by_key(|kind| Reverse(kind.size));
    kinds
}

fn kind_of(name: &str) -> FileKind {
    let extension = name
        .rsplit_once('.')
        .map(|(_, extension)| extension.to_ascii_lowercase());
    match extension.as_deref().unwrap_or_default() {
        "jpg" | "jpeg" | "png" | "gif" | "webp" | "svg" | "ico" | "bmp" | "avif" => FileKind::Image,
        "mp4" | "webm" | "mov" | "avi" | "mkv" => FileKind::Video,
        "mp3" | "ogg" | "wav" | "flac" | "aac" | "m4a" | "opus" => FileKind::Audio,
        "pdf" | "doc" | "docx" | "xls" | "xlsx" | "ppt" | "pptx" | "txt" | "csv" | "json"
        | "xml" => FileKind::Document,
        _ => FileKind::Other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(name: &str, size: u64) -> StoredFile {
        StoredFile {
            filename: name.to_owned(),
            size,
            modified_at: 0,
        }
    }

    #[test]
    fn kinds_go_by_the_end_of_the_name_and_the_largest_is_first() {
        let kinds = by_kind(&[
            file("1.PNG", 5),
            file("2.mp4", 100),
            file("3.jpeg", 6),
            file("4", 1),
        ]);

        let kinds: Vec<_> = kinds
            .iter()
            .map(|kind| (kind.kind, kind.count, kind.size))
            .collect();
        assert_eq!(
            kinds,
            [
                (FileKind::Video, 1, 100),
                (FileKind::Image, 2, 11),
                (FileKind::Other, 1, 1)
            ]
        );
    }

    #[test]
    fn a_directory_that_is_not_there_is_empty() {
        let nowhere = std::env::temp_dir().join("veyvox-there-is-no-such-directory");
        assert_eq!(files_in(&nowhere).unwrap(), []);
    }
}
