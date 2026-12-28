use std::{path::PathBuf, sync::Arc};

/// What can go wrong with the database itself.
#[derive(Debug, Clone, thiserror::Error)]
pub enum StoreError {
    /// SQLite refused something. Shared, because a failed commit fails every
    /// change in it.
    #[error("the database refused the operation: {0}")]
    Sqlite(Arc<rusqlite::Error>),
    /// A file could not be read or written.
    #[error("cannot use {path}: {source}")]
    File {
        /// Which file.
        path: PathBuf,
        /// Why.
        source: Arc<std::io::Error>,
    },
    /// The file was written by a newer version.
    #[error("the database has schema {found}, and this version knows up to {known}")]
    TooNew {
        /// The schema of the file.
        found: u32,
        /// The newest one this version has.
        known: u32,
    },
    /// The operation panicked, and nothing of it was kept.
    #[error("a database operation panicked")]
    Panicked,
    /// The store is shutting down.
    #[error("the database is closed")]
    Closed,
}

impl StoreError {
    pub(crate) fn file(path: impl Into<PathBuf>, source: std::io::Error) -> Self {
        Self::File {
            path: path.into(),
            source: Arc::new(source),
        }
    }
}

impl From<rusqlite::Error> for StoreError {
    fn from(error: rusqlite::Error) -> Self {
        Self::Sqlite(Arc::new(error))
    }
}

/// The result of a database operation.
pub type Result<T, E = StoreError> = std::result::Result<T, E>;
