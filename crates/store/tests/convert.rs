//! The database of the TypeScript server, converted.
//!
//! `fixtures/legacy.sql` is the schema of that server, generated from its
//! migrations, so this fails if the two drift apart.
#![expect(
    clippy::unwrap_used,
    reason = "clippy only exempts functions marked as tests, not their helpers"
)]

use std::{fs, path::PathBuf};

use rstest::rstest;
use tempfile::TempDir;
use veyvox_store::{
    Options, Store,
    convert::{ConvertError, Kind, Report, convert, examine},
    rusqlite::{Connection, types::Value},
};

const SCHEMA: &str = include_str!("fixtures/legacy.sql");

/// A small instance: two people, a bot, one space, one direct message.
const ROWS: &str = "
    INSERT INTO instance_settings (id, instance_name, worker_id, updated_at) VALUES (1, 'My place', 7, 1);
    INSERT INTO users (id, username, password_hash, is_admin, created_at) VALUES
      ('9007199254740993', 'alice', 'hash-a', 1, 10), ('102', 'bob', 'hash-b', NULL, 11);
    INSERT INTO users (id, username, password_hash, is_bot, bot_owner_id, bot_requested_permissions, created_at)
      VALUES ('103', 'bot', '', 1, '102', '2048', 12);
    INSERT INTO spaces (id, name, owner_id, created_at) VALUES ('200', 'Space', '9007199254740993', 20);
    INSERT INTO space_members (space_id, user_id, joined_at) VALUES ('200', '9007199254740993', 20), ('200', '102', 21);
    INSERT INTO roles (id, space_id, name, permissions, created_at) VALUES
      ('200', '200', '@everyone', '1024', 20), ('201', '200', 'Mods', NULL, 21);
    INSERT INTO member_roles VALUES ('200', '102', '201');
    INSERT INTO channel_categories (id, space_id, name, created_at) VALUES ('300', '200', 'Text', 22);
    INSERT INTO channels (id, space_id, name, type, category_id, created_at) VALUES ('301', '200', 'general', 'text', '300', 23);
    INSERT INTO channel_overrides VALUES ('301', 'role', '201', '2', '0'), ('301', 'member', '102', '0', '4');
    INSERT INTO messages (id, channel_id, user_id, reply_to_id, content, created_at) VALUES
      ('401', '301', '102', NULL, 'hello', 30), ('402', '301', '9007199254740993', '401', 'hi @bob', 31);
    INSERT INTO dm_channels (id, pair_key, created_at) VALUES ('500', '102:9007199254740993', 24);
    INSERT INTO dm_members VALUES ('500', '102', 0), ('500', '9007199254740993', 1);
    INSERT INTO dm_messages (id, dm_channel_id, user_id, reply_to_id, content, created_at) VALUES
      ('501', '500', '102', NULL, 'psst', 32), ('502', '500', '9007199254740993', '501', 'what', 33);
    INSERT INTO reactions VALUES ('601', '401', '102', '👍', 40);
    INSERT INTO dm_reactions VALUES ('602', '501', '9007199254740993', '👎', 41);
    INSERT INTO pinned_messages VALUES ('611', '301', '401', '102', 42);
    INSERT INTO dm_pinned_messages VALUES ('612', '500', '501', NULL, 43);
    INSERT INTO attachments (id, message_id, dm_message_id, uploader_id, filename, original_name, mimetype, size, duration, created_at) VALUES
      ('701', '401', NULL, '102', 'a.png', 'cat.png', 'image/png', 5, NULL, 50),
      ('702', NULL, '501', '102', 'b.ogg', 'b.ogg', 'audio/ogg', 6, 1.5, 51),
      ('703', NULL, NULL, '102', 'c.txt', 'c.txt', 'text/plain', 7, 2, 52);
    INSERT INTO pin_read_states VALUES ('102', '301', NULL, 60), ('102', NULL, '500', 61);
    INSERT INTO read_states VALUES ('102', '301', '402', 62), ('102', '500', '502', 63);
    INSERT INTO sticker_assets VALUES ('00ff', 70);
    INSERT INTO personal_stickers VALUES ('102', '00ff', 'wave', 71);
    INSERT INTO bot_tokens VALUES ('0123456789abcdef', '103', 'token-hash', 'main', 72, NULL);
";

struct Legacy {
    directory: TempDir,
}

impl Legacy {
    fn with(sql: &str) -> Self {
        let legacy = Self {
            directory: tempfile::tempdir().unwrap(),
        };
        let connection = Connection::open(legacy.path("backspace.db")).unwrap();
        // As lax as a file edited by hand.
        connection
            .pragma_update(None, "foreign_keys", false)
            .unwrap();
        connection
            .execute_batch(&format!("BEGIN; {SCHEMA} {ROWS} {sql}; COMMIT"))
            .unwrap();
        legacy
    }

    fn path(&self, name: &str) -> PathBuf {
        self.directory.path().join(name)
    }

    fn convert(&self) -> Result<Report, ConvertError> {
        convert(&self.path("backspace.db"), &self.path("veyvox.db"))
    }

    fn converted(&self) -> Connection {
        self.convert().unwrap();
        Connection::open(self.path("veyvox.db")).unwrap()
    }
}

fn rows(connection: &Connection, sql: &str) -> Vec<Vec<Value>> {
    let mut statement = connection.prepare(sql).unwrap();
    let width = statement.column_count();
    statement
        .query_map([], |row| (0..width).map(|index| row.get(index)).collect())
        .unwrap()
        .map(Result::unwrap)
        .collect()
}

fn one<T: veyvox_store::rusqlite::types::FromSql>(connection: &Connection, sql: &str) -> T {
    connection.query_row(sql, [], |row| row.get(0)).unwrap()
}

#[test]
fn every_row_of_a_sound_database_is_converted() {
    let report = Legacy::with("").convert().unwrap();

    let skipped: Vec<_> = report
        .tables
        .iter()
        .filter(|table| table.skipped > 0)
        .collect();
    assert!(skipped.is_empty(), "{skipped:?}");
}

#[test]
fn every_table_of_the_old_schema_is_converted() {
    let legacy = Legacy::with("");
    let mut converted: Vec<_> = legacy
        .convert()
        .unwrap()
        .tables
        .iter()
        .map(|table| table.table)
        .collect();
    converted.sort_unstable();
    converted.dedup();

    let old = Connection::open(legacy.path("backspace.db")).unwrap();
    let old = rows(
        &old,
        "SELECT name FROM sqlite_master WHERE type = 'table' AND name <> '__drizzle_migrations' ORDER BY name",
    );
    let old: Vec<_> = old
        .iter()
        .map(|row| match row.as_slice() {
            [Value::Text(name)] => name.as_str(),
            other => panic!("not a name: {other:?}"),
        })
        .collect();

    assert_eq!(converted, old);
}

/// Columns the conversion does not carry over on purpose, or carries under another name.
const NOT_CARRIED: &[(&str, &str)] = &[
    // Who is online is known by the running server, not by the file.
    ("users", "status"),
];

#[test]
fn no_column_of_a_table_that_kept_its_name_is_forgotten() {
    let legacy = Legacy::with("");
    let new = legacy.converted();
    new.execute(
        "ATTACH ?1 AS legacy",
        [legacy.path("backspace.db").to_str().unwrap()],
    )
    .unwrap();

    let forgotten = rows(
        &new,
        "SELECT tab.name, col.name FROM legacy.sqlite_master AS tab, pragma_table_info(tab.name, 'legacy') AS col \
         WHERE tab.type = 'table' \
         AND tab.name IN (SELECT name FROM main.sqlite_master) \
         AND col.name NOT IN ('channel_id', 'dm_channel_id', 'dm_message_id') \
         AND col.name NOT IN (SELECT name FROM pragma_table_info(tab.name, 'main'))",
    );
    let known: Vec<Vec<Value>> = NOT_CARRIED
        .iter()
        .map(|(table, column)| {
            vec![
                Value::Text((*table).to_owned()),
                Value::Text((*column).to_owned()),
            ]
        })
        .collect();

    assert_eq!(forgotten, known);
}

/// The same question to both databases has the same answer.
#[rstest]
#[case::accounts(
    "SELECT id, username, password_hash, coalesce(is_admin, 0), is_bot, bot_owner_id, created_at FROM users ORDER BY id",
    "SELECT CAST(id AS TEXT), username, password_hash, is_admin, is_bot, CAST(bot_owner_id AS TEXT), created_at \
     FROM users ORDER BY CAST(id AS TEXT)"
)]
#[case::messages(
    "SELECT id, channel_id, user_id, reply_to_id, content, type, created_at FROM messages UNION ALL \
     SELECT id, dm_channel_id, user_id, reply_to_id, content, type, created_at FROM dm_messages ORDER BY id",
    "SELECT CAST(id AS TEXT), CAST(conversation_id AS TEXT), CAST(user_id AS TEXT), CAST(reply_to_id AS TEXT), \
     content, type, created_at FROM messages ORDER BY id"
)]
#[case::reactions(
    "SELECT id, message_id, user_id, emoji FROM reactions UNION ALL SELECT id, dm_message_id, user_id, emoji FROM dm_reactions ORDER BY id",
    "SELECT CAST(id AS TEXT), CAST(message_id AS TEXT), CAST(user_id AS TEXT), emoji FROM reactions ORDER BY id"
)]
#[case::pins(
    "SELECT id, channel_id, message_id, pinned_by_id FROM pinned_messages UNION ALL \
     SELECT id, dm_channel_id, message_id, pinned_by_id FROM dm_pinned_messages ORDER BY id",
    "SELECT CAST(id AS TEXT), CAST(conversation_id AS TEXT), CAST(message_id AS TEXT), CAST(pinned_by_id AS TEXT) FROM pins ORDER BY id"
)]
#[case::attachments(
    "SELECT id, coalesce(message_id, dm_message_id), filename, size, duration FROM attachments ORDER BY id",
    "SELECT CAST(id AS TEXT), CAST(message_id AS TEXT), filename, size, duration FROM attachments ORDER BY id"
)]
#[case::read_states(
    "SELECT user_id, channel_id, last_read_message_id, updated_at FROM read_states ORDER BY channel_id",
    "SELECT CAST(user_id AS TEXT), CAST(conversation_id AS TEXT), CAST(last_read_message_id AS TEXT), updated_at \
     FROM read_states ORDER BY conversation_id"
)]
#[case::overrides(
    "SELECT channel_id, target_type, target_id, allow, deny FROM channel_overrides ORDER BY target_id",
    "SELECT CAST(channel_id AS TEXT), target_type, CAST(target_id AS TEXT), CAST(allow AS TEXT), CAST(deny AS TEXT) \
     FROM channel_overrides ORDER BY target_id"
)]
#[case::tokens(
    "SELECT id, bot_id, token_hash FROM bot_tokens",
    "SELECT id, CAST(bot_id AS TEXT), token_hash FROM bot_tokens"
)]
#[case::instance(
    "SELECT instance_name, worker_id FROM instance_settings",
    "SELECT instance_name, worker_id FROM instance_settings"
)]
fn both_databases_say_the_same(#[case] old_question: &str, #[case] new_question: &str) {
    let legacy = Legacy::with("");
    let new = legacy.converted();
    let old = Connection::open(legacy.path("backspace.db")).unwrap();

    let expected = rows(&old, old_question);

    assert_ne!(expected.len(), 0);
    assert_eq!(rows(&new, new_question), expected);
}

#[test]
fn an_installed_game_is_kept_and_nothing_optional_is_decided() {
    let legacy = Legacy::with(
        "INSERT INTO installed_games (id, manifest_url, name, version, installed_at, updated_at, previous_version, \
         approved_permissions_json, signing_key) VALUES \
         ('dice', 'https://example.com/dice.json', 'Dice', '1.1.0', 1, 2, '1.0.0', '[\"realtime.data\"]', 'key'); \
         INSERT INTO space_enabled_games VALUES ('200', 'dice', 0, 3); \
         INSERT INTO game_player_stats (game_id, space_id, user_id, total_xp, wins, completed_rounds) \
         VALUES ('dice', '200', '102', 50, 1, 2)",
    );
    let new = legacy.converted();
    let text = |text: &str| Value::Text(text.to_owned());

    assert_eq!(
        rows(
            &new,
            "SELECT version, previous_version, approved_permissions_json, signing_key, \
             optional_permissions_json, permission_decisions_json FROM installed_games"
        ),
        [[
            text("1.1.0"),
            text("1.0.0"),
            text("[\"realtime.data\"]"),
            text("key"),
            Value::Null,
            text("{}")
        ]]
    );
    assert_eq!(
        one::<i64>(&new, "SELECT enabled FROM space_enabled_games"),
        0
    );
    assert_eq!(
        one::<i64>(&new, "SELECT total_xp FROM game_player_stats"),
        50
    );
}

#[test]
fn a_bookmark_of_what_a_webhook_said_is_kept() {
    let legacy = Legacy::with(
        "INSERT INTO message_bookmarks (id, user_id, kind, message_id, channel_id, author_id, author_name, \
         message_created_at, created_at) VALUES ('801', '102', 'channel', '401', '301', 'webhook:77', 'Robot', 1, 2)",
    );

    assert_eq!(
        one::<i64>(
            &legacy.converted(),
            "SELECT author_id FROM message_bookmarks WHERE id = 801"
        ),
        77
    );
}

#[test]
fn programs_and_browsers_out_there_keep_working() {
    let legacy = Legacy::with(
        "UPDATE instance_settings SET push_vapid_public_key = 'public', push_vapid_private_key = 'private'; \
         INSERT INTO push_subscriptions VALUES ('https://push.example.com/x', '102', 'key', 'auth', 80, 81, 82); \
         INSERT INTO webhooks VALUES ('77', '301', '102', 'Robot', 'r.png', 'hash', 83); \
         INSERT INTO messages (id, channel_id, user_id, content, created_at) VALUES ('403', '301', 'webhook:77', '', 34); \
         INSERT INTO webhook_messages VALUES ('403', '77', 'Robot', 'Deploys', NULL, '[]', '[{\"id\":\"403-0\"}]')",
    );
    let new = legacy.converted();
    let old = Connection::open(legacy.path("backspace.db")).unwrap();

    for question in [
        "SELECT push_vapid_public_key, push_vapid_private_key FROM instance_settings",
        "SELECT endpoint, CAST(user_id AS TEXT), p256dh, auth, created_at, registered_at, expires_at FROM push_subscriptions",
        "SELECT CAST(id AS TEXT), CAST(channel_id AS TEXT), name, avatar, token_hash FROM webhooks",
        "SELECT CAST(message_id AS TEXT), webhook_name, name, mention_role_ids, embeds FROM webhook_messages",
        "SELECT id, token_hash, name FROM bot_tokens",
    ] {
        let expected = rows(&old, question);
        assert_eq!(expected.len(), 1, "{question}");
        assert_eq!(rows(&new, question), expected, "{question}");
    }
}

#[test]
fn a_role_without_permissions_grants_none() {
    assert_eq!(
        one::<i64>(
            &Legacy::with("").converted(),
            "SELECT permissions FROM roles WHERE id = 201"
        ),
        0
    );
}

#[test]
fn permissions_by_name_become_their_bits() {
    let legacy =
        Legacy::with("UPDATE roles SET permissions = '[\"VIEW_CHANNEL\"]' WHERE id = '201'");

    assert_eq!(
        one::<i64>(
            &legacy.converted(),
            "SELECT permissions FROM roles WHERE id = 201"
        ),
        2
    );
}

#[rstest]
#[case::nobody_named_it("Backspace", "Veyvox")]
#[case::somebody_did("Backspace club", "Backspace club")]
fn only_the_old_default_name_changes(#[case] old: &str, #[case] new: &str) {
    let legacy = Legacy::with(&format!(
        "UPDATE instance_settings SET instance_name = '{old}'"
    ));

    assert_eq!(
        one::<String>(
            &legacy.converted(),
            "SELECT instance_name FROM instance_settings"
        ),
        new
    );
}

#[test]
fn a_reference_to_something_gone_becomes_empty() {
    let legacy = Legacy::with("UPDATE messages SET reply_to_id = '999' WHERE id = '402'");

    let reply = one::<Option<i64>>(
        &legacy.converted(),
        "SELECT reply_to_id FROM messages WHERE id = 402",
    );

    assert_eq!(reply, None);
}

#[rstest]
#[case::without_its_channel(
    "INSERT INTO messages (id, channel_id, user_id, created_at) VALUES ('403', '999', '102', 1)"
)]
#[case::with_an_id_that_is_no_number(
    "INSERT INTO messages (id, channel_id, user_id, created_at) VALUES ('4x', '301', '102', 1)"
)]
#[case::with_an_id_in_another_form(
    "INSERT INTO messages (id, channel_id, user_id, created_at) VALUES ('0401', '301', '102', 1)"
)]
fn a_row_that_cannot_exist_is_left_out_and_counted(#[case] row: &str) {
    let report = Legacy::with(row).convert().unwrap();

    let messages = report
        .tables
        .iter()
        .find(|table| table.table == "messages")
        .unwrap();

    assert_eq!((messages.rows, messages.skipped), (3, 1));
}

#[test]
fn a_database_that_was_not_upgraded_first_is_refused() {
    let legacy = Legacy::with("UPDATE __drizzle_migrations SET created_at = created_at - 1");

    assert!(matches!(legacy.convert(), Err(ConvertError::TooOld)));
    assert!(!legacy.path("veyvox.db").exists());
}

/// Nothing the old server writes meanwhile may be lost.
#[test]
fn a_database_that_a_server_has_open_is_not_converted_until_it_stops() {
    let legacy = Legacy::with("");
    let server = Connection::open(legacy.path("backspace.db")).unwrap();
    server
        .execute_batch(
            "PRAGMA journal_mode = WAL; UPDATE users SET username = 'carol' WHERE id = '102'",
        )
        .unwrap();

    assert!(matches!(legacy.convert(), Err(ConvertError::InUse(_))));
    assert!(!legacy.path("veyvox.db").exists());

    drop(server);
    assert_eq!(
        one::<String>(
            &legacy.converted(),
            "SELECT username FROM users WHERE id = 102"
        ),
        "carol"
    );
}

/// What a server left that was killed: its newest rows are only in the -wal.
#[test]
fn the_old_files_of_a_killed_server_are_read_and_not_changed() {
    let legacy = Legacy::with("");
    let server = Connection::open(legacy.path("backspace.db")).unwrap();
    server
        .execute_batch(
            "PRAGMA journal_mode = WAL; UPDATE users SET username = 'carol' WHERE id = '102';",
        )
        .unwrap();
    let left = ["killed.db", "killed.db-wal"].map(|name| legacy.path(name));
    for path in &left {
        let name = path.file_name().unwrap().to_str().unwrap();
        fs::copy(legacy.path(&name.replace("killed", "backspace")), path).unwrap();
    }
    let before = left.each_ref().map(|path| fs::read(path).unwrap());

    assert_eq!(examine(&left[0]).unwrap(), Kind::Legacy);
    convert(&left[0], &legacy.path("veyvox.db")).unwrap();

    let converted = Connection::open(legacy.path("veyvox.db")).unwrap();
    let name: String = one(&converted, "SELECT username FROM users WHERE id = 102");
    assert_eq!(name, "carol");
    assert_eq!(left.each_ref().map(|path| fs::read(path).unwrap()), before);
}

#[test]
fn a_database_says_whose_it_is() {
    let legacy = Legacy::with("");
    legacy.convert().unwrap();

    assert_eq!(examine(&legacy.path("backspace.db")).unwrap(), Kind::Legacy);
    assert_eq!(examine(&legacy.path("veyvox.db")).unwrap(), Kind::Current);
}

#[rstest]
#[case::older_than_can_be_converted("UPDATE __drizzle_migrations SET created_at = 1")]
#[case::newer_than_this_version("PRAGMA user_version = 1000")]
fn a_database_this_version_cannot_use_is_not_called_good(#[case] sql: &str) {
    let legacy = Legacy::with("");
    let path = legacy.path("backspace.db");
    Connection::open(&path).unwrap().execute_batch(sql).unwrap();

    assert!(examine(&path).is_err());
}

#[test]
fn a_damaged_database_is_noticed() {
    let legacy = Legacy::with("");
    let path = legacy.path("backspace.db");
    let whole = fs::read(&path).unwrap();
    fs::write(&path, &whole[..whole.len() / 2]).unwrap();

    assert!(examine(&path).is_err());
}

#[test]
fn a_database_is_not_converted_twice() {
    let legacy = Legacy::with("");
    legacy.convert().unwrap();

    assert!(matches!(
        legacy.convert(),
        Err(ConvertError::AlreadyConverted(_))
    ));
}

#[test]
fn a_conversion_that_fails_leaves_only_the_old_file() {
    // Two messages with one id, which only two databases merged by hand can have.
    let legacy = Legacy::with(
        "INSERT INTO dm_messages (id, dm_channel_id, user_id, created_at) VALUES ('401', '500', '102', 1)",
    );

    assert!(legacy.convert().is_err());

    let left: Vec<_> = fs::read_dir(legacy.directory.path())
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();
    assert_eq!(left, ["backspace.db"]);
}

#[test]
fn what_an_interrupted_conversion_left_is_replaced() {
    let legacy = Legacy::with("");
    fs::write(legacy.path("veyvox.db.converting"), "half a database").unwrap();

    assert!(legacy.convert().is_ok());
    assert!(!legacy.path("veyvox.db.converting").exists());
}

#[tokio::test]
async fn the_new_database_opens_as_a_store() {
    let legacy = Legacy::with("");
    legacy.convert().unwrap();

    let store = Store::open(&legacy.path("veyvox.db"), &Options::default()).unwrap();
    let messages: i64 = store
        .read(|connection| {
            Ok::<_, veyvox_store::StoreError>(connection.query_row(
                "SELECT count(*) FROM messages",
                [],
                |row| row.get(0),
            )?)
        })
        .await
        .unwrap();

    assert_eq!(messages, 4);
}

#[test]
fn a_call_the_old_server_did_not_finish_is_known_as_open() {
    let legacy = Legacy::with(
        r#"INSERT INTO dm_messages (id, dm_channel_id, user_id, type, content, created_at) VALUES
             ('503', '500', '102', 'system', '{"event":"call_history","startedAt":1,"status":"active"}', 34),
             ('504', '500', '102', 'system', '{"event":"call_history","startedAt":1,"status":"ended"}', 35)"#,
    );

    let open = rows(&legacy.converted(), "SELECT message_id FROM open_calls");

    assert_eq!(open, [[Value::Integer(503)]]);
}
