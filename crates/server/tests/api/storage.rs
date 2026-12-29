//! What is deleted when, and what never is.

use std::{
    fs::{self, File},
    io::ErrorKind,
    path::PathBuf,
    sync::Mutex,
    time::Duration,
};

use base64::{Engine as _, prelude::BASE64_STANDARD};
use image::ImageFormat;
use serde_json::{Value, json};
use veyvox_protocol::admin::DiskStage;
use veyvox_services::storage::DiskUsage;
use veyvox_store::StoreError;

use crate::{
    common::{Person, TestServer},
    raw::{home, picture},
};

const HOUR: u64 = 60 * 60;
const DAY: u64 = 24 * HOUR;

struct Scene {
    server: TestServer,
    alice: Person,
    channel: String,
}

async fn scene() -> Scene {
    let server = TestServer::start().await;
    let alice = server.person("alice").await;
    let (_, channel) = home(&alice).await;
    Scene {
        server,
        alice,
        channel,
    }
}

impl Scene {
    fn uploads(&self) -> PathBuf {
        self.server.directory.path().join("uploads")
    }

    /// Puts a file there that nothing knows.
    fn stray(&self, name: &str) {
        fs::create_dir_all(self.uploads().join(name).parent().unwrap()).unwrap();
        fs::write(self.uploads().join(name), [7; 100]).unwrap();
    }

    fn is_there(&self, name: &str) -> bool {
        self.uploads().join(name).exists()
    }

    async fn sql(&self, sql: &'static str) {
        let run = self.server.app.store.write(move |write| {
            write.execute_batch(sql)?;
            Ok::<_, StoreError>(())
        });
        run.await.unwrap();
    }

    async fn count(&self, sql: &'static str) -> i64 {
        let count = self.server.app.store.read(move |connection| {
            Ok::<_, StoreError>(connection.query_row(sql, [], |row| row.get(0))?)
        });
        count.await.unwrap()
    }

    /// Lets time pass for all that is there.
    async fn wait(&self, seconds: u64) {
        let past = i64::try_from(seconds * 1000).unwrap();
        let shift = self.server.app.store.write(move |write| {
            for table in [
                "attachments",
                "sticker_assets",
                "game_icon_assets",
                "game_icons",
            ] {
                write.execute(
                    &format!("UPDATE {table} SET created_at = created_at - ?1"),
                    [past],
                )?;
            }
            Ok::<_, StoreError>(())
        });
        shift.await.unwrap();

        let mut directories = vec![self.uploads()];
        while let Some(directory) = directories.pop() {
            for entry in fs::read_dir(directory).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    directories.push(path);
                } else {
                    let file = match File::options().write(true).open(&path) {
                        Ok(file) => file,
                        // A new avatar is made smaller meanwhile, in a file that goes away.
                        Err(error) if error.kind() == ErrorKind::NotFound => continue,
                        Err(error) => panic!("{}: {error}", path.display()),
                    };
                    let modified = file.metadata().unwrap().modified().unwrap();
                    file.set_modified(modified - Duration::from_secs(seconds))
                        .unwrap();
                }
            }
        }
    }

    /// A picture somebody uploaded, by its id.
    async fn upload(&self) -> String {
        let photo = picture(900, 400, ImageFormat::Png);
        let location = self.alice.announce("a.png", photo.len()).await;
        let whole = self.alice.part(&location, 0, &photo).await.json();
        whole["id"].as_str().unwrap().to_owned()
    }

    async fn say(&self, content: &str, attachments: Value) -> String {
        let path = format!("/api/channels/{}/messages", self.channel);
        let body = json!({ "content": content, "attachments": attachments });
        let said = self.alice.post(&path, &body).await.ok();
        said["id"].as_str().unwrap().to_owned()
    }

    async fn sent(&self) -> String {
        let id = self.upload().await;
        self.say("look", json!([id])).await;
        id
    }

    async fn sticker(&self, width: u32) -> String {
        let image = BASE64_STANDARD.encode(picture(width, width, ImageFormat::Png));
        let kept = self
            .alice
            .post("/api/stickers", &json!({ "name": "A cat", "image": image }))
            .await
            .ok();
        kept["token"].as_str().unwrap().to_owned()
    }

    async fn turn_on(&self) {
        self.sql("UPDATE instance_settings SET disk_cleanup_enabled = 1")
            .await;
    }
}

#[tokio::test]
async fn only_what_nothing_shows_is_deleted() {
    let scene = scene().await;
    let app = &scene.server.app;
    let sent = scene.sent().await;
    let forgotten = scene.upload().await;
    let avatar = scene.upload().await;
    let changed = json!({ "avatar": format!("/api/uploads/{avatar}.png") });
    scene.alice.patch("/api/users/@me", &changed).await.ok();
    for name in [
        "old.zip",
        "banner.png",
        "copy.png",
        "said.png",
        "legacy.png",
        "horn.wav",
        "kept.png",
    ] {
        scene.stray(name);
    }
    scene
        .sql(
            "UPDATE spaces SET banner = 'banner.png';
             UPDATE users SET banner = '/api/uploads/legacy.png';
             INSERT INTO webhook_messages (message_id, webhook_id, webhook_name, name, avatar, mention_role_ids, embeds)
               SELECT id, 1, 'a', 'a', 'said.png', '[]', '[]' FROM messages LIMIT 1;
             INSERT INTO soundboard_sounds (id, space_id, uploader_id, name, emoji, filename, duration_seconds, created_at)
               SELECT 1, id, owner_id, 'a', 'a', 'horn.wav', 1, 0 FROM spaces;
             INSERT INTO message_bookmarks (id, user_id, kind, message_id, channel_id, author_id, author_name, message_created_at, created_at)
               SELECT 1, id, 'channel', 1, 1, 1, 'a', 0, 0 FROM users;
             INSERT INTO bookmark_attachments (bookmark_id, position, original_name, mimetype, size, source_filename, filename)
               VALUES (1, 0, 'a', 'image/png', 1, 'b.png', 'kept.png');",
        )
        .await;
    scene.wait(2 * HOUR).await;
    scene.stray("new.zip");
    let young = scene.upload().await;

    let stats = app.storage_stats().await.unwrap();
    // Two pictures nobody sent count apart as long as their row is there.
    assert_eq!((stats.orphaned_files, stats.orphaned_size), (2, 200));
    assert_eq!(
        (stats.unlinked_attachments, stats.dangling_attachments),
        (1, 0)
    );
    assert_eq!(stats.total_files, stats.referenced_files + 2);
    assert_eq!(
        stats.breakdown.iter().map(|kind| kind.count).sum::<u64>(),
        stats.total_files
    );
    let orphans = app.orphaned_files().await.unwrap();
    let mut orphans: Vec<_> = orphans.iter().map(|file| file.filename.as_str()).collect();
    orphans.sort_unstable();
    assert_eq!(orphans, ["copy.png", "old.zip"]);

    let would = app.clean_storage(true).await.unwrap();
    assert!(scene.is_there("old.zip") && scene.is_there(&format!("{forgotten}.png")));
    let did = app.clean_storage(false).await.unwrap();

    // The forgotten picture has a small one.
    assert_eq!((did.deleted_files, did.deleted_attachment_records), (4, 1));
    assert_eq!(
        (would.deleted_files, would.freed_bytes),
        (did.deleted_files, did.freed_bytes)
    );
    assert_eq!(would.deleted_attachment_records, 1);
    for gone in [
        "old.zip",
        "copy.png",
        &format!("{forgotten}.png"),
        &format!("{forgotten}_thumb.webp"),
    ] {
        assert!(!scene.is_there(gone), "{gone}");
    }
    for name in [
        "banner.png",
        "said.png",
        "legacy.png",
        "horn.wav",
        "kept.png",
        "new.zip",
        &format!("{sent}.png"),
        &format!("{sent}_thumb.webp"),
        &format!("{avatar}.png"),
        &format!("{young}.png"),
    ] {
        assert!(scene.is_there(name), "{name}");
    }
}

#[tokio::test]
async fn a_sticker_stays_as_long_as_somebody_sees_it() {
    let scene = scene().await;
    let app = &scene.server.app;
    let mut stickers = Vec::new();
    for width in 10..15 {
        stickers.push(scene.sticker(width).await);
    }
    let [kept, said, reacted, packed, unused] = &stickers[..] else {
        unreachable!()
    };
    let message = scene.say(said, json!([])).await;
    let id = |token: &str| token.rsplit('/').next().unwrap().replace(".webp", "");
    let (packed_id, kept_id, reaction) = (id(packed), id(kept), reacted.clone());
    let message: i64 = message.parse().unwrap();
    let set = app.store.write(move |write| {
        write.execute_batch(
            "INSERT INTO sticker_packs (id, name, created_at, updated_at) VALUES ('p', 'p', 0, 0);
             INSERT INTO sticker_pack_versions (id, pack_id, version, name, created_at) VALUES ('v', 'p', 1, 'p', 0);",
        )?;
        write.execute(
            "INSERT INTO sticker_pack_items (id, pack_id, version_id, asset_id, name, created_at) \
             VALUES ('i', 'p', 'v', ?1, 'a', 0)",
            [packed_id],
        )?;
        write.execute(
            "INSERT INTO reactions (message_id, user_id, emoji, created_at) SELECT ?1, id, ?2, 0 FROM users",
            (message, reaction),
        )?;
        write.execute("DELETE FROM personal_stickers WHERE sticker_id <> ?1", [kept_id])?;
        Ok::<_, StoreError>(())
    });
    set.await.unwrap();
    let file = |token: &str| format!("stickers/{}.webp", id(token));

    // Whoever uploaded it may still be about to use it.
    scene.wait(2 * HOUR).await;
    assert_eq!(app.clean_storage(false).await.unwrap().deleted_files, 0);
    scene.stray("stickers/half.tmp");
    scene.wait(DAY).await;
    let would = app.clean_storage(true).await.unwrap();
    let did = app.clean_storage(false).await.unwrap();

    // The sticker, its small version and what was left of another.
    assert_eq!((would.deleted_files, did.deleted_files), (3, 3));
    assert!(!scene.is_there(&file(unused)) && !scene.is_there("stickers/half.tmp"));
    for token in [kept, said, reacted, packed] {
        assert!(scene.is_there(&file(token)), "{token}");
    }
    assert_eq!(scene.count("SELECT count(*) FROM sticker_assets").await, 4);
}

#[tokio::test]
async fn the_icon_of_a_game_stays_for_a_year_after_somebody_brought_it() {
    let scene = scene().await;
    let app = &scene.server.app;
    let image = BASE64_STANDARD.encode(picture(20, 20, ImageFormat::Png));
    let body = json!({ "image": image });
    let icon = scene.alice.post("/api/game-icons", &body).await.ok();
    let file = format!("game-icons/{}.webp", icon["id"].as_str().unwrap());

    scene.wait(300 * DAY).await;
    app.clean_storage(false).await.unwrap();
    assert!(scene.is_there(&file));
    scene.alice.post("/api/game-icons", &body).await.ok();
    scene.wait(300 * DAY).await;
    app.clean_storage(false).await.unwrap();
    assert!(scene.is_there(&file));

    scene.wait(100 * DAY).await;
    assert_eq!(app.clean_storage(true).await.unwrap().deleted_files, 1);
    assert_eq!(app.clean_storage(false).await.unwrap().deleted_files, 1);
    assert!(!scene.is_there(&file));
    assert_eq!(scene.count("SELECT count(*) FROM game_icons").await, 0);
}

#[tokio::test]
async fn old_files_of_messages_go_and_the_messages_stay() {
    let scene = scene().await;
    let app = &scene.server.app;
    let (old, twice, avatar) = (scene.sent().await, scene.sent().await, scene.sent().await);
    scene.wait(10 * DAY).await;
    let young = scene.sent().await;
    let name = format!("{twice}.png");
    let picture = format!("{avatar}.png");
    let show = app.store.write(move |write| {
        // Shown again by a newer message.
        write.execute(
            "UPDATE attachments SET filename = ?1 WHERE id = (SELECT max(id) FROM attachments)",
            [name],
        )?;
        write.execute("UPDATE users SET avatar = ?1", [picture])?;
        Ok::<_, StoreError>(())
    });
    show.await.unwrap();

    let would = app.clean_old_media(5, true).await.unwrap();
    assert!(scene.is_there(&format!("{old}.png")));
    let did = app.clean_old_media(5, false).await.unwrap();

    assert_eq!(
        (
            would.deleted_attachment_records,
            did.deleted_attachment_records
        ),
        (2, 2)
    );
    assert!(!scene.is_there(&format!("{old}.png")));
    assert!(!scene.is_there(&format!("{old}_thumb.webp")));
    for name in [&twice, &avatar, &young] {
        assert!(scene.is_there(&format!("{name}.png")), "{name}");
    }
    assert_eq!(scene.count("SELECT count(*) FROM messages").await, 4);
    assert_eq!(
        app.clean_old_media(5, false).await.unwrap().deleted_files,
        0
    );
}

fn used(percent: u64) -> DiskUsage {
    DiskUsage {
        total_bytes: 1000,
        used_bytes: percent * 10,
    }
}

#[tokio::test]
async fn nothing_makes_room_until_the_owner_says_so_and_the_disk_is_full() {
    let scene = scene().await;
    let app = &scene.server.app;
    scene.stray("old.zip");
    scene.wait(2 * HOUR).await;

    let refusal = app.sweep_disk().await.unwrap_err();
    assert!(format!("{refusal:?}").contains("DiskCleanupDisabled"));
    assert_eq!(app.relieve(|| Some(used(99))).await.unwrap(), None);
    let status = serde_json::to_value(app.disk_status().await.unwrap()).unwrap();
    assert_eq!(status["enabled"], false);
    assert_eq!(status["thresholdPercent"], 90);
    assert_eq!(status["checkIntervalMinutes"], 15);
    assert!(status["usedPercent"].as_f64().unwrap() > 0.0);
    assert_eq!(status["lastRun"], Value::Null);

    scene.turn_on().await;
    assert_eq!(app.relieve(|| Some(used(89))).await.unwrap(), None);
    assert_eq!(app.relieve(|| None).await.unwrap(), None);
    assert!(scene.is_there("old.zip"));
}

#[tokio::test]
async fn a_full_disk_first_loses_what_nobody_sees_and_then_the_oldest_files() {
    let scene = scene().await;
    let app = &scene.server.app;
    scene.turn_on().await;
    let mut old = Vec::new();
    for _ in 0..5 {
        let mut some = Vec::new();
        for _ in 0..5 {
            some.push(scene.upload().await);
        }
        scene.say("look", json!(some)).await;
        old.extend(some);
    }
    scene.stray("old.zip");
    scene.wait(40 * DAY).await;
    let young = scene.sent().await;
    let left = || {
        old.iter()
            .filter(|id| scene.is_there(&format!("{id}.png")))
            .count()
    };
    let measured = |values: &[u64]| {
        let values = Mutex::new(values.iter().rev().copied().collect::<Vec<_>>());
        move || {
            let mut values = values.lock().unwrap();
            let value = if values.len() > 1 {
                values.pop()
            } else {
                values.last().copied()
            };
            value.map(used)
        }
    };

    let run = app.relieve(measured(&[91, 89])).await.unwrap().unwrap();
    assert_eq!((run.stage, run.deleted_files), (DiskStage::Safe, 1));
    assert!((run.used_percent_before - 91.0).abs() < 0.01);
    assert!((run.used_percent_after - 89.0).abs() < 0.01);
    assert_eq!(left(), 25);

    // Enough after the first twenty.
    let run = app
        .relieve(measured(&[95, 95, 95, 79]))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(run.stage, DiskStage::Media);
    assert_eq!(left(), 5);
    assert!(scene.is_there(&format!("{}.png", old[24])));

    // Never enough: what is new stays anyway.
    app.relieve(measured(&[99])).await.unwrap().unwrap();
    assert_eq!(left(), 0);
    assert!(scene.is_there(&format!("{young}.png")));
    let status = serde_json::to_value(app.disk_status().await.unwrap()).unwrap();
    assert_eq!(status["lastRun"]["stage"], "media");
    assert_eq!(status["lastRun"]["usedPercentBefore"], 99.0);
}

#[tokio::test]
async fn an_upload_that_stopped_long_ago_goes_and_one_that_goes_on_stays() {
    let scene = scene().await;
    let app = &scene.server.app;
    let old = scene.alice.announce("a.zip", 100).await;
    scene.alice.part(&old, 0, &[1; 60]).await;
    scene.wait(3 * HOUR).await;
    let young = scene.alice.announce("b.zip", 100).await;
    scene.alice.part(&young, 0, &[1; 10]).await;

    assert_eq!(app.storage_stats().await.unwrap().stale_tus_sessions, 1);
    assert_eq!(
        app.clean_unfinished_uploads(2, true)
            .await
            .unwrap()
            .deleted_files,
        1
    );
    let did = app.clean_unfinished_uploads(2, false).await.unwrap();

    assert!(did.deleted_files == 1 && did.freed_bytes >= 60);
    let status = async |location: &str| scene.alice.tus("HEAD", location, &[], &[]).await.status;
    assert_eq!((status(&old).await, status(&young).await), (404, 200));
}
