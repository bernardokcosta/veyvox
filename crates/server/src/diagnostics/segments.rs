//! The files the records are in: a row of them, of which the oldest goes when there is
//! no more room.

use std::{
    fs::{self, DirBuilder, File, Metadata, OpenOptions},
    io::{self, Write as _},
    path::{Path, PathBuf},
};

const PREFIX: &str = "diagnostics-";
const SUFFIX: &str = ".jsonl";
const DIGITS: usize = 15;
/// The longest record.
const MAX_RECORD: u64 = 16_384;

/// How much room there is.
#[derive(Debug, Clone, Copy)]
pub struct Room {
    /// For all files.
    pub total: u64,
    /// For each of them.
    pub file: u64,
}

impl Default for Room {
    fn default() -> Self {
        Self {
            total: 4_500_000_000,
            file: 25_000_000,
        }
    }
}

struct Segment {
    number: u64,
    size: u64,
}

/// The files of one directory. Nothing else may write to them.
pub struct Segments {
    directory: PathBuf,
    room: Room,
    /// The oldest first.
    files: Vec<Segment>,
    next: u64,
}

/// Why a record was not written.
#[derive(Debug, thiserror::Error)]
pub enum Problem {
    /// It is too long. The next one may not be.
    #[error("the record is too long")]
    TooLong,
    /// The files are not as they were left, or cannot be written.
    #[error(transparent)]
    Files(#[from] io::Error),
}

impl Segments {
    /// Finds the files in a directory, and makes it if there is none.
    ///
    /// # Errors
    ///
    /// Fails if it cannot, or if something in there is a link: a log is a place where
    /// one could make the server write to another file.
    pub fn open(directory: PathBuf, room: Room) -> io::Result<Self> {
        make_private(&directory)?;
        if !fs::symlink_metadata(&directory)?.is_dir() {
            return Err(strange("the directory of the log is a link"));
        }

        let mut segments = Vec::new();
        for entry in fs::read_dir(&directory)? {
            let entry = entry?;
            let Some(number) = entry.file_name().to_str().and_then(number_of) else {
                continue;
            };
            let metadata = fs::symlink_metadata(entry.path())?;
            check(&metadata)?;
            segments.push(Segment {
                number,
                size: metadata.len(),
            });
        }
        segments.sort_unstable_by_key(|segment| segment.number);

        let mut opened = Self {
            directory,
            room,
            next: segments.last().map_or(0, |last| last.number + 1),
            files: segments,
        };
        opened.make_room(0)?;
        Ok(opened)
    }

    /// Bytes of all files.
    pub fn bytes(&self) -> u64 {
        self.files.iter().map(|segment| segment.size).sum()
    }

    /// How many files there are.
    pub fn count(&self) -> usize {
        self.files.len()
    }

    /// Adds a line.
    ///
    /// # Errors
    ///
    /// Fails if it is too long or cannot be written.
    pub fn append(&mut self, line: &[u8]) -> Result<(), Problem> {
        let size = line.len() as u64;
        if size > MAX_RECORD.min(self.room.file) {
            return Err(Problem::TooLong);
        }

        self.make_room(size)?;
        let mut file = self.file_for(size)?;
        file.write_all(line)?;
        if let Some(last) = self.files.last_mut() {
            last.size += size;
        }
        Ok(())
    }

    fn make_room(&mut self, size: u64) -> io::Result<()> {
        while self.bytes() + size > self.room.total && !self.files.is_empty() {
            fs::remove_file(self.path(self.files[0].number))?;
            self.files.remove(0);
        }
        Ok(())
    }

    /// The last file, or a new one if so much does not fit in there.
    fn file_for(&mut self, size: u64) -> io::Result<File> {
        if let Some(last) = self
            .files
            .last()
            .filter(|last| last.size + size <= self.room.file)
        {
            let path = self.path(last.number);
            let metadata = fs::symlink_metadata(&path)?;
            check(&metadata)?;
            if metadata.len() != last.size {
                return Err(strange("somebody else writes to the log"));
            }
            return OpenOptions::new().append(true).open(path);
        }

        let number = self.next;
        let mut options = OpenOptions::new();
        // Never one that is there: it could be a link.
        options.append(true).create_new(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        let file = options.open(self.path(number))?;

        self.next += 1;
        self.files.push(Segment { number, size: 0 });
        Ok(file)
    }

    fn path(&self, number: u64) -> PathBuf {
        self.directory
            .join(format!("{PREFIX}{number:0DIGITS$}{SUFFIX}"))
    }
}

/// The files of the log in a directory, the oldest first. None if there is no such directory.
///
/// # Errors
///
/// Fails if it cannot be read.
pub fn files_of(directory: &Path) -> io::Result<Vec<PathBuf>> {
    let entries = match fs::read_dir(directory) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        entries => entries?,
    };
    let mut files = Vec::new();
    for entry in entries {
        let entry = entry?;
        if let Some(number) = entry.file_name().to_str().and_then(number_of) {
            files.push((number, entry.path()));
        }
    }
    files.sort_unstable();
    Ok(files.into_iter().map(|(_, path)| path).collect())
}

/// The number in the name of a file, if it is one of the log.
fn number_of(name: &str) -> Option<u64> {
    let number = name.strip_prefix(PREFIX)?.strip_suffix(SUFFIX)?;
    let is_number = number.len() == DIGITS && number.bytes().all(|byte| byte.is_ascii_digit());
    is_number.then(|| number.parse().ok()).flatten()
}

fn make_private(directory: &Path) -> io::Result<()> {
    let mut builder = DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.create(directory)
}

fn check(metadata: &Metadata) -> io::Result<()> {
    #[cfg(unix)]
    let has_one_name = std::os::unix::fs::MetadataExt::nlink(metadata) == 1;
    #[cfg(not(unix))]
    let has_one_name = true;

    if metadata.is_file() && has_one_name {
        Ok(())
    } else {
        Err(strange("a file of the log is a link"))
    }
}

fn strange(what: &str) -> io::Error {
    io::Error::other(what)
}

#[cfg(test)]
mod tests {
    use tempfile::TempDir;

    use super::*;

    const SMALL: Room = Room {
        total: 25,
        file: 10,
    };

    fn names(directory: &TempDir) -> Vec<String> {
        let mut names: Vec<_> = fs::read_dir(directory.path())
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn the_oldest_records_go_when_there_is_no_more_room() {
        let directory = TempDir::new().unwrap();
        let mut segments = Segments::open(directory.path().to_owned(), SMALL).unwrap();

        for line in ["aaaaaa\n", "bbbbbb\n", "cccccc\n", "dddddd\n"] {
            segments.append(line.as_bytes()).unwrap();
        }

        assert_eq!(segments.bytes(), 21);
        assert_eq!(
            names(&directory),
            [
                "diagnostics-000000000000001.jsonl",
                "diagnostics-000000000000002.jsonl",
                "diagnostics-000000000000003.jsonl"
            ]
        );
    }

    #[test]
    fn records_go_on_after_a_restart() {
        let directory = TempDir::new().unwrap();
        let open = || Segments::open(directory.path().to_owned(), SMALL).unwrap();
        open().append(b"aaa\n").unwrap();
        fs::write(directory.path().join("notes.txt"), "of somebody else").unwrap();

        let mut segments = open();
        segments.append(b"bbb\n").unwrap();

        assert_eq!((segments.count(), segments.bytes()), (1, 8));
        let path = directory.path().join("diagnostics-000000000000000.jsonl");
        assert_eq!(fs::read_to_string(path).unwrap(), "aaa\nbbb\n");
    }

    #[test]
    fn a_record_that_is_too_long_is_not_written() {
        let directory = TempDir::new().unwrap();
        let mut segments = Segments::open(directory.path().to_owned(), SMALL).unwrap();

        let refused = segments.append(b"0123456789\n");

        assert!(matches!(refused, Err(Problem::TooLong)));
        assert_eq!(segments.count(), 0);
    }

    #[test]
    fn a_file_somebody_else_writes_to_is_left_alone() {
        let directory = TempDir::new().unwrap();
        let mut segments = Segments::open(directory.path().to_owned(), SMALL).unwrap();
        segments.append(b"aaa\n").unwrap();
        let path = directory.path().join("diagnostics-000000000000000.jsonl");
        fs::write(&path, "something else").unwrap();

        assert!(matches!(segments.append(b"b\n"), Err(Problem::Files(_))));
        assert_eq!(fs::read_to_string(path).unwrap(), "something else");
    }

    #[cfg(unix)]
    #[test]
    fn a_link_is_not_followed() {
        let directory = TempDir::new().unwrap();
        let other = directory.path().join("other");
        fs::write(&other, "").unwrap();
        let link = directory.path().join("diagnostics-000000000000000.jsonl");
        std::os::unix::fs::symlink(other, link).unwrap();

        assert!(Segments::open(directory.path().to_owned(), SMALL).is_err());
    }
}
