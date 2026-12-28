//! The sounds of a space.

use std::time::Duration;

use base64::{Engine as _, prelude::BASE64_STANDARD};
use serde_json::{Value, json};
use veyvox_store::StoreError;

use crate::{
    common::{Answer, Person, Socket, TestServer},
    raw::{fetch, home},
    voice::{self, join, status},
};

const ATTACH_FILES: i64 = 1 << 12;

/// A silent sound.
fn wav(seconds: f64) -> Vec<u8> {
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a few seconds"
    )]
    let size = (seconds * 48_000.0) as u32 * 2;
    let mut file = b"RIFF".to_vec();
    file.extend((size + 36).to_le_bytes());
    file.extend(b"WAVEfmt \x10\0\0\0\x01\0\x01\0");
    file.extend(48_000_u32.to_le_bytes());
    file.extend(96_000_u32.to_le_bytes());
    file.extend(b"\x02\0\x10\0data");
    file.extend(size.to_le_bytes());
    file.resize(file.len() + usize::try_from(size).unwrap(), 0);
    file
}

fn sound(seconds: f64) -> Value {
    json!({ "name": " Horn ", "emoji": "📯", "audio": BASE64_STANDARD.encode(wav(seconds)) })
}

#[track_caller]
fn refused(answer: &Answer, status: u16, code: &str) {
    assert_eq!(answer.refusal(), (status, code.to_owned()));
}

struct Scene {
    server: TestServer,
    owner: Person,
    member: Person,
    stranger: Person,
    space: String,
    path: String,
}

async fn scene() -> Scene {
    let server = TestServer::start().await;
    // The first administers the instance and is in no space.
    let stranger = server.person("admin").await;
    let owner = server.person("alice").await;
    let member = server.person("bob").await;
    let (space, _) = home(&owner).await;
    server.join(&member, &space).await;
    Scene {
        path: format!("/api/spaces/{space}/soundboard"),
        server,
        owner,
        member,
        stranger,
        space,
    }
}

impl Scene {
    async fn allow(&self, permissions: i64) {
        let (app, space_id) = (self.server.app.clone(), self.space.parse().unwrap());
        let set = self.server.app.store.write(move |write| {
            write.execute(
                "UPDATE roles SET permissions = ?2 WHERE id = ?1",
                (space_id, permissions),
            )?;
            app.facts.refresh_space(write, space_id).unwrap();
            Ok::<_, StoreError>(())
        });
        set.await.unwrap();
    }
}

#[tokio::test]
async fn a_sound_is_there_for_the_whole_space() {
    let scene = scene().await;
    let mut socket = scene.owner.connect().await;

    let added = scene.member.post(&scene.path, &sound(0.5)).await;
    let event = socket.wait_for("soundboard_updated").await;

    assert_eq!(added.status, 201);
    let added = added.ok();
    assert_eq!(event["spaceId"], scene.space);
    assert_eq!(
        (
            &added["name"],
            &added["durationSeconds"],
            &added["uploaderId"]
        ),
        (&json!("Horn"), &json!(0.5), &json!(scene.member.id))
    );
    let board = scene.owner.get(&scene.path).await.ok();
    assert_eq!(board["sounds"], json!([added]));
    assert_eq!(
        board["settings"],
        json!({ "enabled": true, "allowMemberUploads": true, "maxDurationSeconds": 30.0, "maxSounds": 100 })
    );
    let file = fetch(
        &scene.server,
        &format!("/api/uploads/{}", added["filename"].as_str().unwrap()),
    )
    .await;
    assert_eq!(file.header("content-type"), Some("audio/wav"));
    assert_eq!(file.body, wav(0.5));
}

#[tokio::test]
async fn only_members_have_anything_to_do_with_it() {
    let scene = scene().await;
    let id = scene.member.post(&scene.path, &sound(0.5)).await.ok()["id"].clone();
    let one = format!("{}/{}", scene.path, id.as_str().unwrap());
    let label = json!({ "name": "a", "emoji": "b" });

    // Not even an admin.
    for answer in [
        scene.stranger.get(&scene.path).await,
        scene.stranger.post(&scene.path, &sound(0.5)).await,
        scene.stranger.patch(&one, &label).await,
        scene.stranger.delete(&one).await,
    ] {
        refused(&answer, 403, "not_space_member");
    }
    assert_eq!(scene.server.get(&scene.path).await.status, 401);
}

#[tokio::test]
async fn whoever_manages_the_space_decides_what_it_allows() {
    let scene = scene().await;
    let settings = format!("{}/settings", scene.path);
    let new = json!({ "enabled": true, "allowMemberUploads": false, "maxDurationSeconds": 1.0, "maxSounds": 1 });

    refused(
        &scene.member.patch(&settings, &new).await,
        403,
        "missing_permission",
    );
    assert_eq!(scene.owner.patch(&settings, &new).await.ok(), new);

    let refusal = scene.member.post(&scene.path, &sound(0.5)).await;
    refused(&refusal, 403, "missing_permission");
    assert_eq!(refusal.json()["details"]["permission"], "MANAGE_SPACE");
    refused(
        &scene.owner.post(&scene.path, &sound(1.1)).await,
        400,
        "soundboard_duration_limit",
    );
    scene.owner.post(&scene.path, &sound(1.0)).await.ok();
    refused(
        &scene.owner.post(&scene.path, &sound(1.0)).await,
        409,
        "soundboard_full",
    );

    let off = json!({ "enabled": false, "allowMemberUploads": true, "maxDurationSeconds": 1, "maxSounds": 2 });
    scene.owner.patch(&settings, &off).await.ok();
    refused(
        &scene.owner.post(&scene.path, &sound(1.0)).await,
        403,
        "soundboard_disabled",
    );
    for (name, value) in [
        ("maxDurationSeconds", json!(31)),
        ("maxDurationSeconds", json!(0)),
        ("maxSounds", json!(0)),
        ("maxSounds", json!(101)),
        ("enabled", Value::Null),
    ] {
        let mut wrong = off.clone();
        wrong[name] = value;
        refused(
            &scene.owner.patch(&settings, &wrong).await,
            400,
            "validation_failed",
        );
    }
}

#[tokio::test]
async fn a_member_needs_the_permission_to_send_files() {
    let scene = scene().await;

    scene.allow(0).await;
    refused(
        &scene.member.post(&scene.path, &sound(0.5)).await,
        403,
        "missing_permission",
    );
    scene.allow(ATTACH_FILES).await;
    assert_eq!(
        scene.member.post(&scene.path, &sound(0.5)).await.status,
        201
    );
}

#[tokio::test]
async fn a_sound_is_changed_by_whoever_added_it_or_manages_the_space() {
    let scene = scene().await;
    let carol = scene.server.person("carol").await;
    scene.server.join(&carol, &scene.space).await;
    let added = scene.member.post(&scene.path, &sound(0.5)).await.ok();
    let one = format!("{}/{}", scene.path, added["id"].as_str().unwrap());
    let label = |name: &str| json!({ "name": name, "emoji": "🎺" });

    refused(
        &carol.patch(&one, &label("a")).await,
        403,
        "missing_permission",
    );
    refused(&carol.delete(&one).await, 403, "missing_permission");
    let changed = scene.member.patch(&one, &label("Trumpet")).await.ok();
    assert_eq!(
        (&changed["name"], &changed["emoji"]),
        (&json!("Trumpet"), &json!("🎺"))
    );
    scene.owner.patch(&one, &label("Horn")).await.ok();
    for wrong in ["", " ", &"x".repeat(49)] {
        refused(
            &scene.member.patch(&one, &label(wrong)).await,
            400,
            "validation_failed",
        );
    }

    let file = scene
        .server
        .directory
        .path()
        .join("uploads")
        .join(added["filename"].as_str().unwrap());
    assert!(file.exists());
    scene.owner.delete(&one).await.ok();
    refused(&scene.owner.delete(&one).await, 404, "soundboard_not_found");
    for _ in 0..100 {
        if !file.exists() {
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    panic!("the file of a deleted sound stays");
}

#[tokio::test]
async fn what_is_no_sound_is_refused_and_so_are_too_many() {
    let scene = scene().await;
    let send = |audio: Vec<u8>| {
        let body = json!({ "name": "a", "emoji": "b", "audio": BASE64_STANDARD.encode(audio) });
        let (owner, path) = (scene.owner.clone(), scene.path.clone());
        async move { owner.post(&path, &body).await }
    };

    refused(
        &send(b"<script>".to_vec()).await,
        400,
        "soundboard_invalid_audio",
    );
    refused(&send(wav(0.05)).await, 400, "soundboard_invalid_audio");
    let mut longer = wav(0.5);
    longer.push(0);
    refused(&send(longer).await, 400, "soundboard_invalid_audio");
    let blank = json!({ "name": " ", "emoji": "b", "audio": "AAAA" });
    refused(
        &scene.owner.post(&scene.path, &blank).await,
        400,
        "validation_failed",
    );
    assert_eq!(scene.owner.get(&scene.path).await.ok()["sounds"], json!([]));

    for _ in 0..6 {
        send(wav(0.1)).await.ok();
    }
    refused(&send(wav(0.1)).await, 429, "rate_limited");
}

/// A call of Alice and Bob in a space with a sound.
async fn call() -> (voice::Scene, Socket, Socket, String) {
    let scene = voice::Scene::on(TestServer::start().await).await;
    let path = format!("/api/spaces/{}/soundboard", scene.space);
    let kept = scene.alice.post(&path, &sound(0.5)).await.ok();
    let mut alice = scene.alice.connect().await;
    let mut bob = scene.bob.connect().await;
    join(&mut alice, &scene.channel).await;
    alice.wait_for("voice_state_update").await;
    join(&mut bob, &scene.channel).await;
    bob.wait_for("voice_state_update").await;

    let path = format!("{path}/{}/play", kept["id"].as_str().unwrap());
    (scene, alice, bob, path)
}

#[tokio::test]
async fn a_sound_is_played_for_everybody_in_the_call_who_hears() {
    let (scene, mut alice, mut bob, path) = call().await;
    let body = json!({ "channelId": scene.channel });
    // Not in the call with this one.
    let mut other = scene.bob.connect().await;

    let answer = scene.alice.post(&path, &body).await;

    assert_eq!(answer.ok(), json!({ "success": true }));
    let sound = alice.wait_for("soundboard_play").await;
    assert_eq!(bob.wait_for("soundboard_play").await, sound);
    assert_eq!(
        (
            &sound["channelId"],
            &sound["spaceId"],
            &sound["sound"]["name"]
        ),
        (&json!(scene.channel), &json!(scene.space), &json!("Horn"))
    );
    let heard = |events: Vec<Value>| {
        let played = |event: &Value| event["type"] == "soundboard_play";
        events.iter().any(played)
    };
    assert!(!heard(other.drain().await));

    status(&mut bob, &json!({ "isMuted": true, "isDeafened": true })).await;
    alice.wait_for("voice_status_update").await;
    tokio::time::sleep(Duration::from_secs(2)).await;
    scene.alice.post(&path, &body).await.ok();
    alice.wait_for("soundboard_play").await;
    assert!(!heard(bob.drain().await));
    refused(
        &scene.bob.post(&path, &body).await,
        403,
        "soundboard_deafened",
    );
}

#[tokio::test]
async fn whoever_cannot_be_heard_in_the_call_plays_nothing() {
    let (scene, mut alice, mut bob, path) = call().await;
    let body = json!({ "channelId": scene.channel });
    for channel in ["123", "abc"] {
        let answer = scene
            .bob
            .post(&path, &json!({ "channelId": channel }))
            .await;
        refused(&answer, 404, "channel_not_found");
    }
    refused(
        &scene.bob.post(&path, &json!({})).await,
        400,
        "validation_failed",
    );
    let missing = path.replace("/play", "0/play");
    refused(
        &scene.bob.post(&missing, &body).await,
        404,
        "soundboard_not_found",
    );
    let stranger = scene.server.person("carol").await;
    let outside = stranger.post(&path, &body).await;
    assert_eq!(outside.status, 403);

    // Who muted themselves can still play a sound.
    status(&mut bob, &json!({ "isMuted": true })).await;
    alice.wait_for("voice_status_update").await;
    scene.bob.post(&path, &body).await.ok();

    let mute = json!({ "type": "voice_space_mute", "userId": scene.bob.id, "muted": true });
    alice.send(&mute).await;
    bob.wait_for("voice_space_muted").await;
    refused(&scene.bob.post(&path, &body).await, 403, "soundboard_muted");

    bob.send(&json!({ "type": "voice_leave" })).await;
    bob.wait_for("voice_state_update").await;
    refused(
        &scene.bob.post(&path, &body).await,
        403,
        "soundboard_voice_required",
    );
}

#[tokio::test]
async fn sounds_do_not_follow_each_other_too_fast() {
    let (scene, _alice, _bob, path) = call().await;
    let body = json!({ "channelId": scene.channel });
    scene.alice.post(&path, &body).await.ok();

    // One limit is for a person and one for the call.
    refused(&scene.alice.post(&path, &body).await, 429, "rate_limited");
    refused(&scene.bob.post(&path, &body).await, 429, "rate_limited");
}

#[tokio::test]
async fn a_space_that_changed_its_mind_about_sounds_is_silent() {
    let (scene, _alice, _bob, path) = call().await;
    let body = json!({ "channelId": scene.channel });
    let settings = format!("/api/spaces/{}/soundboard/settings", scene.space);
    let mut new = json!({ "enabled": true, "allowMemberUploads": true, "maxDurationSeconds": 0.2, "maxSounds": 5 });

    scene.alice.patch(&settings, &new).await.ok();
    refused(
        &scene.bob.post(&path, &body).await,
        400,
        "soundboard_duration_limit",
    );
    new["enabled"] = json!(false);
    scene.alice.patch(&settings, &new).await.ok();
    refused(
        &scene.bob.post(&path, &body).await,
        403,
        "soundboard_disabled",
    );
}
