//! The database of an instance: one SQLite file, one writer, many readers.
//!
//! [`Store`] is the only way to it. Queries live in the services that need them;
//! this crate knows the schema, how to bring an older file up to date, and how to
//! convert the database of the TypeScript server ([`convert`]).

pub mod backups;
pub mod convert;
mod error;
mod migrations;
mod readers;
mod stats;
mod store;
mod writer;

pub use error::{Result, StoreError};
pub use rusqlite;
pub use stats::Stats;
pub use store::{Options, Store};
pub use writer::Write;
