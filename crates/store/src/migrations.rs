//! Brings a file up to the newest schema.

use rusqlite::Connection;

use crate::{Result, StoreError};

/// Every step since the first schema and the version it leads to. A released step is
/// never changed, only followed by another one.
const STEPS: &[(u32, &str)] = &[
    (1, include_str!("schema/0001_initial.sql")),
    (2, include_str!("schema/0002_terms.sql")),
    (3, include_str!("schema/0003_privacy.sql")),
    (4, include_str!("schema/0004_updates.sql")),
    (5, include_str!("schema/0005_one_games_api.sql")),
];

/// The version the last step leads to.
const NEWEST: u32 = 5;

const VERSION: &str = "user_version";

/// Whether [`migrate`] would change the file. True for a new one.
pub(crate) fn is_pending(connection: &Connection) -> Result<bool> {
    Ok(applied(connection)? < NEWEST)
}

/// Whether the file was made by this server, whichever version of it.
pub(crate) fn has_schema(connection: &Connection) -> Result<bool> {
    Ok(applied(connection)? > 0)
}

/// Applies the steps the file does not have yet, each in a transaction of its own.
pub(crate) fn migrate(connection: &mut Connection) -> Result<()> {
    let applied = applied(connection)?;

    for (version, step) in STEPS.iter().filter(|(version, _)| *version > applied) {
        let transaction = connection.transaction()?;
        transaction.execute_batch(step)?;
        transaction.pragma_update(None, VERSION, version)?;
        transaction.commit()?;
    }

    Ok(())
}

fn applied(connection: &Connection) -> Result<u32> {
    let found = connection.pragma_query_value(None, VERSION, |row| row.get(0))?;

    if found > NEWEST {
        return Err(StoreError::TooNew {
            found,
            known: NEWEST,
        });
    }

    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn migrate_twice_changes_nothing_the_second_time() {
        let mut connection = Connection::open_in_memory().unwrap();
        migrate(&mut connection).unwrap();

        assert!(!is_pending(&connection).unwrap());
        assert!(migrate(&mut connection).is_ok());
    }

    #[test]
    fn steps_are_numbered_from_one_without_gaps() {
        let versions: Vec<u32> = STEPS.iter().map(|(version, _)| *version).collect();

        assert_eq!(versions, (1..=NEWEST).collect::<Vec<_>>());
    }

    #[test]
    fn a_file_of_a_newer_version_is_refused() {
        let mut connection = Connection::open_in_memory().unwrap();
        connection.pragma_update(None, VERSION, NEWEST + 1).unwrap();

        assert!(matches!(
            migrate(&mut connection),
            Err(StoreError::TooNew { .. })
        ));
    }

    /// Tables with few rows, read whole when an account or a space goes, which is rare.
    const SMALL: &[&str] = &[
        "bans",
        "interactions",
        "notification_settings",
        "soundboard_sounds",
        "sticker_pack_versions",
        "sticker_packs",
        "voice_restrictions",
        "webhooks",
    ];

    /// SQLite looks up children by foreign key whenever a parent goes. Without an
    /// index that reads the whole table.
    #[test]
    fn every_foreign_key_of_a_large_table_that_acts_on_delete_has_an_index() {
        let mut connection = Connection::open_in_memory().unwrap();
        migrate(&mut connection).unwrap();
        let mut keys = connection
            .prepare(
                "SELECT child.name, key.\"from\" FROM sqlite_master AS child, \
                 pragma_foreign_key_list(child.name) AS key \
                 WHERE child.type = 'table' AND key.seq = 0 AND key.on_delete <> 'NO ACTION'",
            )
            .unwrap();
        let keys: Vec<(String, String)> = keys
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
            .unwrap()
            .map(Result::unwrap)
            .collect();

        let scanned: Vec<_> = keys
            .iter()
            .filter(|(table, _)| !SMALL.contains(&table.as_str()))
            .filter(|(table, column)| {
                let plan: String = connection
                    .query_row(
                        &format!("EXPLAIN QUERY PLAN SELECT 1 FROM {table} WHERE {column} = 1"),
                        [],
                        |row| row.get("detail"),
                    )
                    .unwrap();
                plan.starts_with("SCAN")
            })
            .collect();

        assert_ne!(keys.len(), 0);
        assert!(scanned.is_empty(), "without an index: {scanned:?}");
    }
}
