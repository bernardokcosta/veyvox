//! Copies of the database in a directory of their own, the last few of each kind.

use std::{
    fs::{self, File, OpenOptions},
    path::{Path, PathBuf},
    process,
    time::{Duration, SystemTime},
};

use rusqlite::Connection;

use crate::{Result, StoreError, store::open_reader};

/// A copy that is still written is called `<name>.<process>.partial`.
const PARTIAL: &str = "partial";
/// Numbers of processes are used again, so an older copy than this is left over
/// whoever has the number now.
const LONGEST_COPY: Duration = Duration::from_hours(6);

/// Why there is a copy.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Reason {
    /// A new version is about to change the schema.
    PreMigration,
    /// It was time for one.
    Scheduled,
    /// Somebody asked for one.
    Manual,
}

impl Reason {
    /// Every reason.
    pub const ALL: [Self; 3] = [Self::PreMigration, Self::Scheduled, Self::Manual];

    /// How it is written in the names of files.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::PreMigration => "pre-migration",
            Self::Scheduled => "scheduled",
            Self::Manual => "manual",
        }
    }

    /// The reason in the name of a file, also of one made by Veyvox 1.x.
    fn of(name: &str) -> Option<Self> {
        let name = name.strip_suffix(".db")?;
        Self::ALL.into_iter().find(|reason| {
            name.strip_suffix(reason.as_str())
                .is_some_and(|rest| rest.ends_with('-'))
        })
    }
}

/// How many copies of each kind stay. The newest one always does.
#[derive(Debug, Clone, Copy)]
#[expect(missing_docs, reason = "the names say it")]
pub struct Keep {
    pub pre_migration: usize,
    pub scheduled: usize,
    pub manual: usize,
}

impl Keep {
    fn of(self, reason: Reason) -> usize {
        let count = match reason {
            Reason::PreMigration => self.pre_migration,
            Reason::Scheduled => self.scheduled,
            Reason::Manual => self.manual,
        };
        count.max(1)
    }
}

/// A finished copy.
#[derive(Debug, Clone)]
#[expect(missing_docs, reason = "the names say it")]
pub struct Backup {
    pub path: PathBuf,
    pub reason: Reason,
    pub bytes: u64,
    pub made_at: SystemTime,
}

/// The directory with the copies.
#[derive(Debug, Clone)]
pub struct Backups {
    directory: PathBuf,
    keep: Keep,
}

impl Backups {
    /// The copies in `directory`.
    #[must_use]
    pub const fn new(directory: PathBuf, keep: Keep) -> Self {
        Self { directory, keep }
    }

    /// Copies the database at `database`, which others may use meanwhile, and deletes
    /// the oldest copies of this kind. Reads the whole file, so not on a thread
    /// somebody waits for.
    ///
    /// # Errors
    ///
    /// Fails if there is no database, or the copy cannot be written. The older copies
    /// are all there then.
    pub fn make(&self, database: &Path, reason: Reason) -> Result<PathBuf> {
        let connection = open_reader(database)?;
        self.sweep()?;
        let path = self.free_path(reason)?;
        write_copy(&connection, &path)?;
        self.prune(reason)?;
        Ok(path)
    }

    /// A path in the directory where nothing is yet.
    ///
    /// # Errors
    ///
    /// Fails if SQLite cannot tell the time.
    pub fn free_path(&self, reason: Reason) -> Result<PathBuf> {
        let now: String = Connection::open_in_memory()?.query_row(
            "SELECT replace(strftime('%Y%m%dT%H%M%f', 'now'), '.', '')",
            [],
            |row| row.get(0),
        )?;
        let reason = reason.as_str();

        let mut path = self.directory.join(format!("veyvox-{now}-{reason}.db"));
        let mut count = 0;
        while path.exists() {
            count += 1;
            path = self
                .directory
                .join(format!("veyvox-{now}-{count:03}-{reason}.db"));
        }
        Ok(path)
    }

    /// The copies there are, the newest first.
    ///
    /// # Errors
    ///
    /// Fails if the directory cannot be read. That there is none is not an error.
    pub fn list(&self) -> Result<Vec<Backup>> {
        let mut backups: Vec<_> = self
            .names()?
            .into_iter()
            .filter_map(|name| {
                let reason = Reason::of(&name)?;
                let path = self.directory.join(name);
                // One that is gone meanwhile is no copy.
                let metadata = fs::metadata(&path).ok()?;
                Some(Backup {
                    path,
                    reason,
                    bytes: metadata.len(),
                    made_at: metadata.modified().ok()?,
                })
            })
            .collect();
        backups.sort_unstable_by(|a, b| (b.made_at, &b.path).cmp(&(a.made_at, &a.path)));
        Ok(backups)
    }

    /// Deletes all but the last copies of a kind.
    ///
    /// # Errors
    ///
    /// Fails if the directory cannot be read. A copy that cannot be deleted stays.
    pub fn prune(&self, reason: Reason) -> Result<()> {
        let old = self
            .list()?
            .into_iter()
            .filter(|backup| backup.reason == reason)
            .skip(self.keep.of(reason));
        for backup in old {
            remove(&backup.path);
        }
        Ok(())
    }

    /// Deletes what copies left that were never finished.
    fn sweep(&self) -> Result<()> {
        for name in self.names()? {
            let Some(process) = writer_of(&name) else {
                continue;
            };
            let path = self.directory.join(name);
            let age = fs::metadata(&path)
                .and_then(|metadata| metadata.modified())
                .ok()
                .and_then(|modified| modified.elapsed().ok());
            // In a container the server always has the same number, and it makes one
            // copy at a time.
            let is_left = process == process::id()
                || has_ended(process)
                || age.is_some_and(|age| age > LONGEST_COPY);
            if is_left {
                remove(&path);
            }
        }
        Ok(())
    }

    fn names(&self) -> Result<Vec<String>> {
        let entries = match fs::read_dir(&self.directory) {
            Ok(entries) => entries,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => return Err(StoreError::file(&self.directory, error)),
        };
        Ok(entries
            .filter_map(|entry| entry.ok()?.file_name().into_string().ok())
            .collect())
    }
}

/// Copies everything `connection` sees to `path`. It appears there once it is
/// complete, checked and on the disk, so half a copy is never taken for one.
pub(crate) fn write_copy(connection: &Connection, path: &Path) -> Result<()> {
    if let Some(directory) = path.parent() {
        fs::create_dir_all(directory).map_err(|error| StoreError::file(directory, error))?;
    }

    let mut partial = path.as_os_str().to_owned();
    partial.push(format!(".{}.{PARTIAL}", process::id()));
    let partial = PathBuf::from(partial);

    let result = connection
        .execute("VACUUM INTO ?1", [partial.to_string_lossy()])
        .map_err(StoreError::from)
        .and_then(|_| check(&partial))
        .and_then(|()| finish(&partial, path).map_err(|error| StoreError::file(path, error)));
    if result.is_err() {
        // It may not even be there.
        let _ = fs::remove_file(&partial);
    }
    result
}

/// Fails unless the whole file can be read and makes sense.
pub(crate) fn check(copy: &Path) -> Result<()> {
    let connection = open_reader(copy)?;
    let result: String = connection.query_row("PRAGMA quick_check(1)", [], |row| row.get(0))?;
    if result == "ok" {
        Ok(())
    } else {
        Err(StoreError::file(copy, std::io::Error::other(result)))
    }
}

/// SQLite leaves it to the system when a copy reaches the disk. A power cut before
/// that would leave a finished name without a database.
fn finish(partial: &Path, path: &Path) -> std::io::Result<()> {
    OpenOptions::new().write(true).open(partial)?.sync_all()?;
    fs::rename(partial, path)?;

    if let Some(directory) = path.parent() {
        // Not every system can do this with a directory, and the copy is there anyway.
        let _ = File::open(directory).and_then(|directory| directory.sync_all());
    }
    Ok(())
}

fn remove(path: &Path) {
    match fs::remove_file(path) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
            tracing::warn!(path = %path.display(), %error, "an old copy cannot be deleted");
        }
        _ => {}
    }
}

/// The process that writes a copy, from its name, or wrote it when it ended.
fn writer_of(name: &str) -> Option<u32> {
    let end = [
        ".partial",
        ".partial-journal",
        ".partial-wal",
        ".partial-shm",
    ]
    .iter()
    .find_map(|end| name.strip_suffix(end))?;
    let (_, process) = end.rsplit_once(".db.")?;
    process.parse().ok()
}

/// Whether a process is known to be gone.
fn has_ended(process: u32) -> bool {
    let processes = Path::new("/proc");
    processes.join("self").exists() && !processes.join(process.to_string()).exists()
}

#[cfg(test)]
mod tests {
    use rstest::rstest;
    use tempfile::TempDir;

    use super::*;

    const KEEP: Keep = Keep {
        pre_migration: 1,
        scheduled: 2,
        manual: 0,
    };

    /// A database, and an empty directory for its copies.
    fn started() -> (TempDir, PathBuf, Backups) {
        let directory = TempDir::new().unwrap();
        let database = directory.path().join("veyvox.db");
        let connection = Connection::open(&database).unwrap();
        connection
            .execute_batch("PRAGMA journal_mode = WAL; CREATE TABLE things (id INTEGER); INSERT INTO things VALUES (7)")
            .unwrap();
        let backups = Backups::new(directory.path().join("backups"), KEEP);
        (directory, database, backups)
    }

    #[rstest]
    #[case("veyvox-20260101T000000000-scheduled.db", Some(Reason::Scheduled))]
    #[case(
        "backspace-20260101T000000000-001-pre-migration.db",
        Some(Reason::PreMigration)
    )]
    #[case("veyvox-20260101T000000000-manual.db.12.partial", None)]
    #[case("scheduled.db", None)]
    #[case("veyvox.db", None)]
    fn the_reason_is_in_the_name(#[case] name: &str, #[case] expected: Option<Reason>) {
        assert_eq!(Reason::of(name), expected);
    }

    #[test]
    fn a_copy_is_a_whole_database_under_a_name_that_sorts() {
        let (_directory, database, backups) = started();

        let path = backups.make(&database, Reason::Manual).unwrap();

        let name = path.file_name().unwrap().to_str().unwrap();
        assert_eq!(name.len(), "veyvox-20260101T000000000-manual.db".len());
        let copy = Connection::open(&path).unwrap();
        let id: i64 = copy
            .query_row("SELECT id FROM things", [], |row| row.get(0))
            .unwrap();
        assert_eq!(id, 7);
        assert_eq!(backups.names().unwrap().len(), 1);
    }

    #[test]
    fn only_the_last_copies_of_a_kind_stay_and_never_none() {
        let (_directory, database, backups) = started();
        let manual = backups.make(&database, Reason::Manual).unwrap();

        let made: Vec<_> = (0..3)
            .map(|_| backups.make(&database, Reason::Scheduled).unwrap())
            .collect();

        let left: Vec<_> = backups
            .list()
            .unwrap()
            .into_iter()
            .map(|backup| backup.path)
            .collect();
        assert_eq!(left, [&made[2], &made[1], &manual].map(Clone::clone));
    }

    #[test]
    fn a_copy_that_fails_leaves_nothing_and_deletes_nothing() {
        let (directory, database, backups) = started();
        for _ in 0..2 {
            backups.make(&database, Reason::Scheduled).unwrap();
        }
        let broken = directory.path().join("broken.db");
        fs::write(&broken, "x".repeat(4096)).unwrap();

        assert!(backups.make(&broken, Reason::Scheduled).is_err());
        assert!(
            backups
                .make(&directory.path().join("none.db"), Reason::Scheduled)
                .is_err()
        );

        assert_eq!(backups.names().unwrap().len(), 2);
    }

    #[test]
    fn what_an_interrupted_copy_left_is_deleted_by_the_next() {
        let (_directory, database, backups) = started();
        fs::create_dir_all(&backups.directory).unwrap();
        let own = format!("veyvox-1-scheduled.db.{}.partial", process::id());
        for name in [
            own.clone(),
            format!("{own}-journal"),
            "notes.partial".to_owned(),
        ] {
            fs::write(backups.directory.join(name), "").unwrap();
        }

        backups.make(&database, Reason::Scheduled).unwrap();

        let names = backups.names().unwrap();
        assert_eq!(names.len(), 2);
        assert!(names.contains(&"notes.partial".to_owned()));
    }
}
