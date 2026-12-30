//! What a caller of the store can rely on.
#![expect(
    clippy::unwrap_used,
    reason = "clippy only exempts functions marked as tests, not their helpers"
)]

use std::sync::{Arc, Mutex};

use tempfile::TempDir;
use tokio::task::JoinSet;
use veyvox_store::{Options, Result, Store, StoreError, Write, rusqlite::Connection};

fn open() -> (Store, TempDir) {
    let directory = tempfile::tempdir().unwrap();
    let store = Store::open(&directory.path().join("veyvox.db"), &Options::default()).unwrap();
    (store, directory)
}

fn add_user(connection: &Connection, id: i64) -> Result<()> {
    connection.execute(
        "INSERT INTO users (id, username, password_hash, created_at) VALUES (?1, 'user' || ?1, '', 0)",
        [id],
    )?;
    Ok(())
}

fn count_users(connection: &Connection) -> Result<i64> {
    Ok(connection.query_row("SELECT count(*) FROM users", [], |row| row.get(0))?)
}

#[tokio::test]
async fn a_stored_change_is_seen_by_the_next_read() {
    let (store, _directory) = open();

    store.write(|write| add_user(write, 1)).await.unwrap();

    assert_eq!(store.read(count_users).await.unwrap(), 1);
}

#[tokio::test]
async fn a_change_that_fails_leaves_nothing_behind() {
    let (store, _directory) = open();

    let result = store
        .write(|write| {
            add_user(write, 1)?;
            add_user(write, 1)
        })
        .await;

    assert!(matches!(result, Err(StoreError::Sqlite(_))));
    assert_eq!(store.read(count_users).await.unwrap(), 0);
}

#[tokio::test]
async fn a_failure_does_not_undo_the_changes_around_it() {
    let (store, _directory) = open();
    store.write(|write| add_user(write, 5)).await.unwrap();

    let mut changes = JoinSet::new();
    for id in 0..10 {
        let store = store.clone();
        changes.spawn(async move { store.write(move |write| add_user(write, id)).await });
    }
    let results = changes.join_all().await;

    assert_eq!(results.iter().filter(|result| result.is_err()).count(), 1);
    assert_eq!(store.read(count_users).await.unwrap(), 10);
}

#[tokio::test]
async fn a_panic_undoes_its_change_and_the_writer_goes_on() {
    let (store, _directory) = open();

    let result: Result<()> = store
        .write(|write| {
            add_user(write, 1)?;
            panic!("a bug in a service");
        })
        .await;

    assert!(matches!(result, Err(StoreError::Panicked)));
    store.write(|write| add_user(write, 2)).await.unwrap();
    assert_eq!(store.read(count_users).await.unwrap(), 1);
}

#[tokio::test]
async fn a_panic_in_a_read_gives_its_connection_back() {
    let directory = tempfile::tempdir().unwrap();
    let options = Options {
        readers: 1,
        ..Options::default()
    };
    let store = Store::open(&directory.path().join("veyvox.db"), &options).unwrap();

    let result: Result<()> = store.read(|_| panic!("a bug in a query")).await;

    assert!(matches!(result, Err(StoreError::Panicked)));
    assert_eq!(store.read(count_users).await.unwrap(), 0);
}

#[tokio::test]
async fn actions_after_commit_run_in_the_order_of_the_changes() {
    let (store, _directory) = open();
    let seen = Arc::new(Mutex::new(Vec::new()));
    let change = |id: i64| {
        let seen = Arc::clone(&seen);
        store.write(move |write: &mut Write<'_>| {
            add_user(write, id)?;
            write.after_commit(move || seen.lock().unwrap().push(id));
            Ok::<_, StoreError>(())
        })
    };

    let (first, second, third) = tokio::join!(change(1), change(2), change(3));
    first.and(second).and(third).unwrap();

    assert_eq!(*seen.lock().unwrap(), [1, 2, 3]);
}

#[tokio::test]
async fn an_undone_change_runs_no_action() {
    let (store, _directory) = open();
    let ran = Arc::new(Mutex::new(false));

    let result = store
        .write({
            let ran = Arc::clone(&ran);
            move |write: &mut Write<'_>| {
                write.after_commit(move || *ran.lock().unwrap() = true);
                add_user(write, 1)?;
                add_user(write, 1)
            }
        })
        .await;

    assert!(result.is_err());
    assert!(!*ran.lock().unwrap());
}

#[tokio::test]
async fn a_reader_cannot_change_anything() {
    let (store, _directory) = open();

    assert!(
        store
            .read(|connection| add_user(connection, 1))
            .await
            .is_err()
    );
}

#[tokio::test]
async fn deleting_a_space_takes_its_messages_along() {
    let (store, _directory) = open();
    store
        .write(|write| {
            add_user(write, 1)?;
            write.execute_batch(
                "INSERT INTO spaces (id, name, owner_id, created_at) VALUES (2, 's', 1, 0);
                 INSERT INTO conversations (id, kind) VALUES (3, 'channel');
                 INSERT INTO channels (id, space_id, name, type, created_at) VALUES (3, 2, 'c', 'text', 0);
                 INSERT INTO messages (id, conversation_id, user_id, created_at) VALUES (4, 3, 1, 0);
                 DELETE FROM spaces WHERE id = 2;",
            )?;
            Ok::<_, StoreError>(())
        })
        .await
        .unwrap();

    let left: i64 = store
        .read(|connection| {
            Ok::<_, StoreError>(connection.query_row(
                "SELECT (SELECT count(*) FROM conversations) + (SELECT count(*) FROM messages)",
                [],
                |row| row.get(0),
            )?)
        })
        .await
        .unwrap();

    assert_eq!(left, 0);
}

#[tokio::test]
async fn a_snapshot_opens_as_a_database_with_the_same_rows() {
    let (store, directory) = open();
    store.write(|write| add_user(write, 1)).await.unwrap();
    let copy = directory.path().join("backups/copy.db");

    store.snapshot(copy.clone()).await.unwrap();

    let copy = Store::open(&copy, &Options::default()).unwrap();
    assert_eq!(copy.read(count_users).await.unwrap(), 1);
}

#[tokio::test]
async fn what_the_database_did_is_counted() {
    let (store, _directory) = open();

    store.write(|write| add_user(write, 1)).await.unwrap();
    store.write(|write| add_user(write, 2)).await.unwrap();
    store.read(count_users).await.unwrap();

    let stats = store.stats();
    assert_eq!((stats.changes, stats.transactions, stats.reads), (2, 2, 1));
    assert_eq!((stats.waiting_changes, stats.waiting_reads), (0, 0));
}

#[tokio::test]
async fn a_file_from_before_the_terms_keeps_its_people_and_gets_a_place_for_them() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("veyvox.db");
    let old = Connection::open(&path).unwrap();
    old.execute_batch(include_str!("../src/schema/0001_initial.sql"))
        .unwrap();
    old.pragma_update(None, "user_version", 1).unwrap();
    add_user(&old, 1).unwrap();
    old.execute(
        "INSERT INTO instance_settings (id, worker_id, updated_at) VALUES (1, 0, 0)",
        [],
    )
    .unwrap();
    drop(old);

    let store = Store::open(&path, &Options::default()).unwrap();

    let found = store
        .read(|connection| {
            let query = "SELECT (SELECT count(*) FROM users), (SELECT count(*) FROM accepted_terms), \
                 terms_revision FROM instance_settings";
            Ok::<(i64, i64, i64), StoreError>(connection.query_row(query, [], |row| {
                Ok((row.get(0)?, row.get(1)?, row.get(2)?))
            })?)
        })
        .await
        .unwrap();
    assert_eq!(found, (1, 0, 0));
}
