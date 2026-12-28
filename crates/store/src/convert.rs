//! Turns the database of the TypeScript server into a new one.
//!
//! The old file is only read. The new one is built next to its final place and
//! takes it once it is complete, so an interrupted conversion starts over.
//!
//! Most columns keep their name. What changes: ids and permissions become
//! numbers, channels and direct messages share the tables of a conversation, and a
//! reference to something that is gone becomes empty. A row that cannot exist
//! without what it refers to is left out and counted in the [`Report`].

use std::{
    collections::HashMap,
    ffi::OsString,
    fmt::Write as _,
    fs, io,
    path::{Path, PathBuf},
};

use rusqlite::{
    Connection, ErrorCode, OpenFlags, OptionalExtension, config::DbConfig, functions::FunctionFlags,
};
use veyvox_domain::permissions::Permissions;

use crate::{StoreError, backups, migrations};

/// When the last migration of the TypeScript server was generated, which is how its
/// ledger names it.
const LAST_LEGACY_MIGRATION: i64 = 1_798_068_561_146;

/// Text columns that hold permissions. Every other text that becomes a number is an id.
const PERMISSIONS: &[&str] = &[
    "allow",
    "bot_requested_permissions",
    "deny",
    "permissions",
    "required_permissions",
];

/// Why a database could not be converted. Nothing was changed.
#[derive(Debug, thiserror::Error)]
pub enum ConvertError {
    /// The old server never finished upgrading this file.
    #[error("the database is older than Veyvox 1.18.7: run that version once, then update again")]
    TooOld,
    /// The old server runs, and what it writes from now on would be missing.
    #[error("a server still has {0} open: stop it first, or let ./update.sh do that")]
    InUse(PathBuf),
    /// There already is a new database.
    #[error("{0} already exists")]
    AlreadyConverted(PathBuf),
    /// The new database would refer to rows it does not have.
    #[error("table {table} of the new database refers to rows that do not exist")]
    Inconsistent {
        /// The table that refers.
        table: String,
    },
    /// The database or a file refused something.
    #[error(transparent)]
    Store(#[from] StoreError),
}

impl From<rusqlite::Error> for ConvertError {
    fn from(error: rusqlite::Error) -> Self {
        Self::Store(error.into())
    }
}

/// Whose a database is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// One of this server.
    Current,
    /// One of Veyvox 1.x that can be converted.
    Legacy,
}

/// Reads all of the database at `path` and says whose it is.
///
/// # Errors
///
/// Fails if it is damaged, or if this version can neither open nor convert it.
pub fn examine(path: &Path) -> Result<Kind, ConvertError> {
    backups::check(path)?;

    let connection = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    if migrations::has_schema(&connection)? {
        return Ok(Kind::Current);
    }
    check_version(path)?;
    Ok(Kind::Legacy)
}

/// What a conversion did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Report {
    /// Every table of the old database, in the order they were read.
    pub tables: Vec<TableReport>,
}

/// What became of one table of the old database.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TableReport {
    /// Its name in the old database.
    pub table: &'static str,
    /// Rows it had.
    pub rows: u64,
    /// Rows left out, because something they need does not exist.
    pub skipped: u64,
}

/// Where the rows of a new table come from.
struct Source {
    table: &'static str,
    from: &'static str,
    /// New columns that had another name, or that are written as SQL over `old`.
    renamed: &'static [(&'static str, &'static str)],
}

const fn same(table: &'static str) -> Source {
    Source {
        table,
        from: table,
        renamed: &[],
    }
}

/// In an order where what a row refers to is already there.
const SOURCES: &[Source] = &[
    same("users"),
    same("friends"),
    same("friend_requests"),
    same("spaces"),
    same("space_members"),
    same("roles"),
    same("member_roles"),
    same("bans"),
    same("join_requests"),
    same("channel_categories"),
    same("category_overrides"),
    Source {
        table: "conversations",
        from: "channels",
        renamed: &[("kind", "'channel'")],
    },
    same("channels"),
    same("channel_overrides"),
    Source {
        table: "conversations",
        from: "dm_channels",
        renamed: &[("kind", "'dm'")],
    },
    same("dm_channels"),
    same("dm_members"),
    same("sidebar_dms"),
    Source {
        table: "messages",
        from: "messages",
        renamed: &[("conversation_id", "old.channel_id")],
    },
    Source {
        table: "messages",
        from: "dm_messages",
        renamed: &[("conversation_id", "old.dm_channel_id")],
    },
    Source {
        table: "message_send_keys",
        from: "message_send_keys",
        renamed: &[("conversation_id", "old.channel_id")],
    },
    Source {
        table: "attachments",
        from: "attachments",
        renamed: &[("message_id", "coalesce(old.message_id, old.dm_message_id)")],
    },
    Source {
        table: "embeds",
        from: "embeds",
        renamed: &[("message_id", "coalesce(old.message_id, old.dm_message_id)")],
    },
    same("reactions"),
    Source {
        table: "reactions",
        from: "dm_reactions",
        renamed: &[("message_id", "old.dm_message_id")],
    },
    Source {
        table: "pins",
        from: "pinned_messages",
        renamed: &[("conversation_id", "old.channel_id")],
    },
    Source {
        table: "pins",
        from: "dm_pinned_messages",
        renamed: &[("conversation_id", "old.dm_channel_id")],
    },
    same("dm_pin_notices"),
    Source {
        table: "pin_read_states",
        from: "pin_read_states",
        renamed: &[(
            "conversation_id",
            "coalesce(old.channel_id, old.dm_channel_id)",
        )],
    },
    Source {
        table: "read_states",
        from: "read_states",
        renamed: &[("conversation_id", "old.channel_id")],
    },
    Source {
        table: "message_bookmarks",
        from: "message_bookmarks",
        // The author of a message from a webhook was "webhook:" and its id.
        renamed: &[("author_id", "replace(old.author_id, 'webhook:', '')")],
    },
    same("bookmark_attachments"),
    same("notification_settings"),
    same("user_space_layout"),
    same("space_folders"),
    same("space_folder_members"),
    same("push_subscriptions"),
    same("voice_restrictions"),
    same("bot_seat_restrictions"),
    same("soundboard_settings"),
    same("soundboard_sounds"),
    same("bot_tokens"),
    same("bot_commands"),
    Source {
        table: "interactions",
        from: "interactions",
        renamed: &[(
            "conversation_id",
            "coalesce(old.channel_id, old.dm_channel_id)",
        )],
    },
    same("webhooks"),
    same("webhook_messages"),
    same("sticker_assets"),
    same("personal_stickers"),
    same("sticker_packs"),
    same("sticker_pack_versions"),
    same("sticker_pack_items"),
    same("user_installed_packs"),
    same("game_icon_assets"),
    same("game_icons"),
    same("installed_games"),
    same("space_enabled_games"),
    same("game_player_stats"),
    same("game_round_results"),
    same("game_round_participants"),
    same("invite_links"),
    same("invite_redemptions"),
    Source {
        table: "instance_settings",
        from: "instance_settings",
        // The name an instance had when nobody gave it one.
        renamed: &[("instance_name", "nullif(old.instance_name, 'Backspace')")],
    },
];

/// Converts the database at `legacy` into a new one at `target`.
///
/// # Errors
///
/// Fails if `target` exists, if a server still uses `legacy`, if that was not upgraded
/// by the last TypeScript version, or if either file cannot be used. `target` does not
/// exist then.
pub fn convert(legacy: &Path, target: &Path) -> Result<Report, ConvertError> {
    if target.exists() {
        return Err(ConvertError::AlreadyConverted(target.to_owned()));
    }
    if is_in_use(legacy)? {
        return Err(ConvertError::InUse(legacy.to_owned()));
    }

    let unfinished = with_suffix(target, ".converting");
    remove_database(&unfinished)?;

    let result = build(legacy, &unfinished);
    if result.is_err() {
        remove_database(&unfinished)?;
    }
    let report = result?;

    fs::rename(&unfinished, target).map_err(|error| StoreError::file(target, error))?;
    Ok(report)
}

fn build(legacy: &Path, path: &Path) -> Result<Report, ConvertError> {
    check_version(legacy)?;

    let mut connection = Connection::open(path).map_err(StoreError::from)?;
    // Only complete files are kept, so there is nothing to recover.
    connection.pragma_update(None, "journal_mode", "OFF")?;
    connection.pragma_update(None, "synchronous", "OFF")?;
    connection.pragma_update(None, "foreign_keys", false)?;
    migrations::migrate(&mut connection)?;
    define_functions(&connection)?;
    // Being the last one to close the old database is no reason to write to it.
    connection.set_db_config(DbConfig::SQLITE_DBCONFIG_NO_CKPT_ON_CLOSE, true)?;
    connection.execute("ATTACH ?1 AS legacy", [legacy.to_string_lossy()])?;

    // One transaction is also one view of the old database.
    let transaction = connection.transaction()?;
    let tables = SOURCES
        .iter()
        .map(|source| copy(&transaction, source))
        .collect::<Result<Vec<_>, _>>()?;
    transaction.execute(
        "UPDATE messages SET reply_to_id = NULL WHERE reply_to_id IS NOT NULL \
         AND NOT EXISTS (SELECT 1 FROM messages AS original WHERE original.id = messages.reply_to_id)",
        [],
    )?;
    // The old server stopped, and with it the calls that were going on.
    transaction.execute(
        "INSERT INTO open_calls SELECT id FROM messages \
         WHERE type = 'system' AND content LIKE '{\"event\":\"call_history\",%' \
         AND json_extract(content, '$.status') IN ('ringing', 'active')",
        [],
    )?;
    transaction.commit()?;

    connection.execute("DETACH legacy", [])?;
    check_references(&connection)?;
    connection
        .execute_batch("PRAGMA synchronous = FULL; PRAGMA journal_mode = DELETE; ANALYZE;")?;
    connection.close().map_err(|(_, error)| error)?;

    // Conversations are read from the tables of their two kinds as well.
    let tables = tables
        .into_iter()
        .zip(SOURCES)
        .filter(|(_, source)| source.table != "conversations")
        .map(|(table, _)| table)
        .collect();
    Ok(Report { tables })
}

/// Whether another connection to the database is open. The old server has one for as
/// long as it runs, and holds a lock with it.
fn is_in_use(database: &Path) -> Result<bool, ConvertError> {
    let connection = Connection::open_with_flags(database, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
    // As in `build`: it stays as it is.
    connection.set_db_config(DbConfig::SQLITE_DBCONFIG_NO_CKPT_ON_CLOSE, true)?;
    connection.pragma_update(None, "locking_mode", "EXCLUSIVE")?;

    let locked = connection.query_row("SELECT count(*) FROM sqlite_master", [], |_| Ok(()));
    match locked {
        Err(error) if error.sqlite_error_code() == Some(ErrorCode::DatabaseBusy) => Ok(true),
        Err(error) => Err(error.into()),
        Ok(()) => Ok(false),
    }
}

fn check_version(legacy: &Path) -> Result<(), ConvertError> {
    let connection = Connection::open_with_flags(legacy, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let has_ledger = connection.table_exists(None, "__drizzle_migrations")?;
    if !has_ledger {
        return Err(ConvertError::TooOld);
    }

    let last: Option<i64> = connection
        .query_row(
            "SELECT max(created_at) FROM __drizzle_migrations",
            [],
            |row| row.get(0),
        )
        .optional()?
        .flatten();

    if last == Some(LAST_LEGACY_MIGRATION) {
        Ok(())
    } else {
        Err(ConvertError::TooOld)
    }
}

/// `snowflake` and `permission_bits`, which read what the old database had as text.
fn define_functions(connection: &Connection) -> rusqlite::Result<()> {
    let flags = FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_DETERMINISTIC;

    connection.create_scalar_function("snowflake", 1, flags, |context| {
        let text = context.get_raw(0).as_str_or_null()?;
        // Only the exact form, or two rows could turn into one.
        Ok(text.and_then(|text| {
            text.parse::<i64>()
                .ok()
                .filter(|id| *id >= 0 && id.to_string() == text)
        }))
    })?;

    connection.create_scalar_function("permission_bits", 1, flags, |context| {
        let text = context.get_raw(0).as_str_or_null()?;
        Ok(text.map(|text| Permissions::from_stored(text).bits().cast_signed()))
    })
}

struct Column {
    name: String,
    kind: String,
    required: bool,
    default: Option<String>,
}

fn columns(connection: &Connection, schema: &str, table: &str) -> rusqlite::Result<Vec<Column>> {
    connection
        .prepare(
            "SELECT name, type, \"notnull\" OR pk > 0, dflt_value FROM pragma_table_info(?1, ?2)",
        )?
        .query_map([table, schema], |row| {
            Ok(Column {
                name: row.get(0)?,
                kind: row.get(1)?,
                required: row.get(2)?,
                default: row.get(3)?,
            })
        })?
        .collect()
}

/// The table and column each column refers to. Keys of several columns are left to
/// the check at the end, and those within a table to the end of its copy.
fn parents(
    connection: &Connection,
    table: &str,
) -> rusqlite::Result<HashMap<String, (String, String)>> {
    connection
        .prepare(
            "SELECT \"from\", \"table\", \"to\" FROM pragma_foreign_key_list(?1) AS key \
             WHERE \"table\" <> ?1 AND NOT EXISTS ( \
               SELECT 1 FROM pragma_foreign_key_list(?1) AS other WHERE other.id = key.id AND other.seq > 0)",
        )?
        .query_map([table], |row| Ok((row.get(0)?, (row.get(1)?, row.get(2)?))))?
        .collect()
}

fn copy(connection: &Connection, source: &Source) -> Result<TableReport, ConvertError> {
    let Source {
        table,
        from,
        renamed,
    } = *source;
    let renamed: HashMap<_, _> = renamed.iter().copied().collect();
    let old: HashMap<_, _> = columns(connection, "legacy", from)?
        .into_iter()
        .map(|column| (column.name, column.kind))
        .collect();
    let parents = parents(connection, table)?;

    let mut names = String::new();
    let mut values = String::new();
    let mut complete = String::from("1");

    for column in columns(connection, "main", table)? {
        let name = column.name.as_str();
        let Some(value) = renamed
            .get(name)
            .map(|sql| (*sql).to_owned())
            .or_else(|| old.contains_key(name).then(|| format!("old.\"{name}\"")))
        else {
            continue;
        };

        // A renamed column is text unless the new one is.
        let was_text = old
            .get(name)
            .is_none_or(|kind| kind.eq_ignore_ascii_case("text"));
        let mut value = match column.kind.as_str() {
            "INTEGER" if PERMISSIONS.contains(&name) => format!("permission_bits({value})"),
            "INTEGER" if was_text => format!("snowflake({value})"),
            kind => format!("CAST({value} AS {kind})"),
        };
        if let Some((parent, key)) = parents.get(name) {
            value = format!("(SELECT \"{key}\" FROM main.{parent} WHERE \"{key}\" = {value})");
        }
        if let Some(default) = &column.default {
            value = format!("coalesce({value}, {default})");
        }
        if name == "worker_id" {
            value = format!("coalesce({value}, abs(random() % 1024))");
        }

        let _ = write!(
            names,
            "{}\"{name}\"",
            if names.is_empty() { "" } else { ", " }
        );
        let _ = write!(
            values,
            "{}{value} AS \"{name}\"",
            if values.is_empty() { "" } else { ", " }
        );
        if column.required {
            let _ = write!(complete, " AND \"{name}\" IS NOT NULL");
        }
    }

    let rows: i64 =
        connection.query_row(&format!("SELECT count(*) FROM legacy.{from}"), [], |row| {
            row.get(0)
        })?;
    let copied = connection.execute(
        &format!(
            "INSERT INTO main.{table} ({names}) \
             SELECT * FROM (SELECT {values} FROM legacy.{from} AS old) WHERE {complete}"
        ),
        [],
    )?;

    let rows = rows.unsigned_abs();
    Ok(TableReport {
        table: from,
        rows,
        skipped: rows - copied as u64,
    })
}

fn check_references(connection: &Connection) -> Result<(), ConvertError> {
    let table = connection
        .query_row(
            "SELECT \"table\" FROM pragma_foreign_key_check",
            [],
            |row| row.get(0),
        )
        .optional()?;

    table.map_or(Ok(()), |table| Err(ConvertError::Inconsistent { table }))
}

fn remove_database(path: &Path) -> Result<(), StoreError> {
    for file in [path.to_owned(), with_suffix(path, "-journal")] {
        match fs::remove_file(&file) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => {
                return Err(StoreError::file(file, error));
            }
            _ => {}
        }
    }
    Ok(())
}

fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut name = OsString::from(path);
    name.push(suffix);
    name.into()
}
