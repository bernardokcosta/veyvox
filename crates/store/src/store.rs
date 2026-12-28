use std::{
    path::{Path, PathBuf},
    time::Duration,
};

use rusqlite::{Connection, OpenFlags};

use crate::{
    Result, Stats, StoreError, Write, backups::write_copy, migrations, readers::Readers,
    writer::Writer,
};

/// How long a connection waits for another process, such as a backup tool.
const BUSY_TIMEOUT: Duration = Duration::from_secs(5);
/// Prepared statements a connection keeps. There are more queries than SQLite's
/// default of 16 has room for.
const STATEMENTS: usize = 256;

/// How to open a [`Store`].
#[derive(Debug, Clone)]
pub struct Options {
    /// Connections that read at the same time.
    pub readers: usize,
    /// Where to put a copy of a file whose schema is about to change. `None`
    /// changes it without one.
    pub snapshot_before_migration: Option<PathBuf>,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            readers: 4,
            snapshot_before_migration: None,
        }
    }
}

/// The database. Cheap to clone; all clones share the same connections.
#[derive(Clone)]
pub struct Store {
    writer: Writer,
    readers: Readers,
}

impl Store {
    /// Opens the file at `path`, creates it if there is none, and brings its schema
    /// up to date.
    ///
    /// # Errors
    ///
    /// Fails if the file cannot be used, is newer than this version, or cannot be
    /// copied before its schema changes. The file is unchanged then.
    pub fn open(path: &Path, options: &Options) -> Result<Self> {
        let existed = path.exists();
        let mut writer = Connection::open(path)?;
        prepare(&writer)?;
        // A commit survives a crash of the server. After a power cut the last ones
        // may be missing, but the file is whole.
        writer.pragma_update(None, "journal_mode", "WAL")?;
        writer.pragma_update(None, "synchronous", "NORMAL")?;

        if existed
            && migrations::is_pending(&writer)?
            && let Some(copy) = &options.snapshot_before_migration
        {
            write_copy(&writer, copy)?;
        }
        migrations::migrate(&mut writer)?;

        let readers = (0..options.readers.max(1))
            .map(|_| open_reader(path))
            .collect::<Result<_>>()?;

        Ok(Self {
            writer: Writer::start(writer)?,
            readers: Readers::new(readers),
        })
    }

    /// Changes the database, all of `change` or nothing.
    ///
    /// Returns once the change is stored. If the caller stops waiting, it happens
    /// anyway.
    ///
    /// # Errors
    ///
    /// Returns what `change` returned, or why it could not be stored.
    pub async fn write<T, E, F>(&self, change: F) -> Result<T, E>
    where
        T: Send + 'static,
        E: From<StoreError> + Send + 'static,
        F: FnOnce(&mut Write<'_>) -> Result<T, E> + Send + 'static,
    {
        self.writer.write(change).await
    }

    /// Reads from the database, everything `query` asks from the same state only if
    /// it opens a transaction.
    ///
    /// # Errors
    ///
    /// Returns what `query` returned, or why it could not run.
    pub async fn read<T, E, F>(&self, query: F) -> Result<T, E>
    where
        T: Send + 'static,
        E: From<StoreError> + Send + 'static,
        F: FnOnce(&Connection) -> Result<T, E> + Send + 'static,
    {
        self.readers.read(query).await
    }

    /// How much it has to do.
    #[must_use]
    pub fn stats(&self) -> Stats {
        let (changes, transactions, waiting_changes) = self.writer.counts();
        let (reads, waiting_reads, busy_readers) = self.readers.counts();
        Stats {
            changes,
            transactions,
            waiting_changes,
            reads,
            waiting_reads,
            busy_readers,
        }
    }

    /// Writes a copy of the whole database to `path`, which must not exist yet.
    /// Changes go on meanwhile and are not in the copy.
    ///
    /// # Errors
    ///
    /// Fails if the copy cannot be written.
    pub async fn snapshot(&self, path: PathBuf) -> Result<()> {
        self.read(move |connection| write_copy(connection, &path))
            .await
    }
}

pub(crate) fn open_reader(path: &Path) -> Result<Connection> {
    let connection = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?;
    prepare(&connection)?;
    Ok(connection)
}

fn prepare(connection: &Connection) -> Result<()> {
    connection.busy_timeout(BUSY_TIMEOUT)?;
    connection.set_prepared_statement_cache_capacity(STATEMENTS);
    connection.pragma_update(None, "foreign_keys", true)?;
    connection.pragma_update(None, "temp_store", "MEMORY")?;
    Ok(())
}
