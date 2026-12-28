//! Calls: joining, what others see, moderators, direct calls, and what the media
//! server is told.

use std::time::Duration;

use serde_json::{Value, json};
use tokio::sync::mpsc;
use veyvox_domain::{ids::UserId, permissions::Permissions};
use veyvox_protocol::media::{Allowed, FromMedia, MediaEvent, MediaRequest, ToMedia};
use veyvox_services::{App, Failure};
use veyvox_store::{Options, Store, StoreError};

use crate::{
    common::{Person, Socket, TestServer},
    dms::{befriend, group, three},
};

/// The second voice channel of the space, and a role that may silence, move and throw
/// out others.
const LOUNGE: &str = "900000000000000001";
const MODERATORS: &str = "900000000000000002";
/// `MUTE_MEMBERS`, `DEAFEN_MEMBERS`, `MOVE_MEMBERS` and `DISCONNECT_MEMBERS`.
const MODERATOR_BITS: u64 = 1 << 22 | 1 << 23 | 1 << 24 | 1 << 26;
const SPEAK: u64 = 1 << 21;
const CONNECT: u64 = 1 << 20;
const VIEW_CHANNEL: u64 = Permissions::VIEW_CHANNEL.bits();

/// A space of Alice with Bob in it.
pub struct Scene {
    pub server: TestServer,
    pub alice: Person,
    pub bob: Person,
    pub space: String,
    pub channel: String,
}

impl Scene {
    async fn new() -> Self {
        Self::on(TestServer::start().await).await
    }

    pub async fn on(server: TestServer) -> Self {
        let alice = server.person("alice").await;
        let bob = server.person("bob").await;
        let space = alice
            .post("/api/spaces", &json!({ "name": "Home" }))
            .await
            .ok()["id"]
            .as_str()
            .unwrap()
            .to_owned();
        server.join(&bob, &space).await;
        let channels = alice.get(&format!("/api/spaces/{space}")).await.ok()["channels"].clone();
        let channel = channels
            .as_array()
            .unwrap()
            .iter()
            .find(|channel| channel["type"] == "voice")
            .unwrap()["id"]
            .as_str()
            .unwrap()
            .to_owned();

        let scene = Self {
            server,
            alice,
            bob,
            space,
            channel,
        };
        scene
            .change(&format!(
                "INSERT INTO conversations (id, kind) VALUES ({LOUNGE}, 'channel');
                 INSERT INTO channels (id, space_id, name, type, position, created_at)
                   VALUES ({LOUNGE}, {space}, 'Lounge', 'voice', 9, 0);
                 INSERT INTO roles (id, space_id, name, position, permissions, created_at)
                   VALUES ({MODERATORS}, {space}, 'Moderators', 5, {MODERATOR_BITS}, 0);",
                space = scene.space,
            ))
            .await;
        scene
    }

    /// Changes the space behind the back of its services, and tells them.
    pub async fn change(&self, sql: &str) {
        let (app, space_id, sql) = (
            self.server.app.clone(),
            self.space.parse().unwrap(),
            sql.to_owned(),
        );
        let changed = self.server.app.store.write(move |write| {
            write.execute_batch(&sql)?;
            app.facts.refresh_space(write, space_id)?;
            write.after_commit(move || app.voice_access_changed(space_id));
            Ok::<_, Failure>(())
        });
        changed.await.unwrap();
    }

    async fn deny(&self, channel: &str, bits: u64) {
        self.change(&format!(
            "INSERT INTO channel_overrides (channel_id, target_type, target_id, allow, deny)
             VALUES ({channel}, 'role', {}, 0, {bits})",
            self.space
        ))
        .await;
    }

    /// Stands in for the media server.
    fn media(&self) -> mpsc::Receiver<ToMedia> {
        let (link, told) = mpsc::channel(64);
        self.server.app.media_started(link);
        told
    }

    /// A conversation of Alice and Bob.
    async fn dm(&self) -> String {
        let id = "900000000000000009";
        let (app, alice, bob) = (
            self.server.app.clone(),
            self.alice.id.clone(),
            self.bob.id.clone(),
        );
        let made = self.server.app.store.write(move |write| {
            write.execute_batch(&format!(
                "INSERT INTO conversations (id, kind) VALUES ({id}, 'dm');
                 INSERT INTO dm_channels (id, pair_key, created_at) VALUES ({id}, '{alice}:{bob}', 0);
                 INSERT INTO dm_members (dm_channel_id, user_id, closed) VALUES ({id}, {alice}, 0), ({id}, {bob}, 1);"
            ))?;
            app.facts.refresh_dm(write, id.parse().unwrap())
        });
        made.await.unwrap();
        id.to_owned()
    }
}

/// Tells what somebody does in the call. What is not named is off.
pub async fn status(socket: &mut Socket, on: &Value) {
    let mut status = json!({
        "type": "voice_status", "isMuted": false, "isDeafened": false, "isCameraOn": false, "isScreenSharing": false,
    });
    for (name, value) in on.as_object().unwrap() {
        status[name] = value.clone();
    }
    socket.send(&status).await;
}

pub async fn join(socket: &mut Socket, channel: &str) {
    socket
        .send(&json!({ "type": "voice_join", "channelId": channel }))
        .await;
}

fn kinds(events: &[Value]) -> Vec<&str> {
    events
        .iter()
        .filter_map(|event| event["type"].as_str())
        .collect()
}

/// What the media server hears next.
async fn next(told: &mut mpsc::Receiver<ToMedia>) -> ToMedia {
    tokio::time::timeout(Duration::from_secs(5), told.recv())
        .await
        .unwrap()
        .unwrap()
}

#[tokio::test]
async fn everybody_who_sees_a_channel_sees_who_joins_and_leaves() {
    let scene = Scene::new().await;
    let mut alice = scene.alice.connect().await;
    let mut bob = scene.bob.connect().await;

    join(&mut bob, &scene.channel).await;
    let joined = alice.wait_for("voice_state_update").await;
    bob.send(&json!({ "type": "voice_leave" })).await;
    let left = alice.wait_for("voice_state_update").await;

    assert_eq!(
        (&joined["channelId"], &joined["userId"], &joined["action"]),
        (&json!(scene.channel), &json!(scene.bob.id), &json!("join"))
    );
    assert_eq!(joined["channelElapsedSeconds"], 0);
    assert_eq!(left["action"], "leave");
}

#[tokio::test]
async fn a_call_is_not_shown_to_somebody_who_cannot_see_its_channel() {
    let scene = Scene::new().await;
    scene
        .change(&format!(
            "INSERT INTO channel_overrides (channel_id, target_type, target_id, allow, deny)
             VALUES ({LOUNGE}, 'member', {}, 0, 2)",
            scene.bob.id
        ))
        .await;
    let mut alice = scene.alice.connect().await;
    let mut bob = scene.bob.connect().await;

    join(&mut alice, LOUNGE).await;
    alice.wait_for("voice_state_update").await;

    assert!(!kinds(&bob.drain().await).contains(&"voice_state_update"));
    let ready = scene.bob.connect().await.ready;
    assert_eq!(ready["voiceStates"], json!({}));
}

#[tokio::test]
async fn a_new_session_starts_with_the_calls_that_are_going_on() {
    let scene = Scene::new().await;
    let mut alice = scene.alice.connect().await;
    join(&mut alice, &scene.channel).await;
    alice
        .send(&json!({
            "type": "voice_status", "isMuted": true, "isDeafened": false, "isCameraOn": true, "isScreenSharing": false,
        }))
        .await;
    alice.wait_for("voice_status_update").await;

    let ready = scene.bob.connect().await.ready;

    assert_eq!(
        ready["voiceStates"][&scene.channel],
        json!([scene.alice.id])
    );
    let status = &ready["voiceUserStates"][&scene.alice.id];
    assert_eq!(
        (&status["isMuted"], &status["isCameraOn"]),
        (&json!(true), &json!(true))
    );
}

#[tokio::test]
async fn joining_another_channel_leaves_the_first() {
    let scene = Scene::new().await;
    let mut alice = scene.alice.connect().await;
    let mut bob = scene.bob.connect().await;

    join(&mut bob, &scene.channel).await;
    join(&mut bob, LOUNGE).await;
    let mut seen = Vec::new();
    for _ in 0..3 {
        let event = alice.wait_for("voice_state_update").await;
        seen.push((event["channelId"].clone(), event["action"].clone()));
    }

    assert_eq!(
        seen,
        [
            (json!(scene.channel), json!("join")),
            (json!(scene.channel), json!("leave")),
            (json!(LOUNGE), json!("join")),
        ]
    );
}

#[tokio::test]
async fn joining_from_another_device_takes_the_call_over() {
    let scene = Scene::new().await;
    let mut phone = scene.bob.connect().await;
    let mut computer = scene.bob.connect().await;

    join(&mut phone, &scene.channel).await;
    phone.wait_for("voice_state_update").await;
    join(&mut computer, &scene.channel).await;
    let displaced = phone.wait_for("voice_disconnected").await;
    // The phone has no say any more.
    phone.send(&json!({ "type": "voice_leave" })).await;
    phone.drain().await;

    assert_eq!(displaced["reason"], "displaced");
    let place = scene
        .server
        .app
        .voice
        .place_of(scene.bob.id.parse().unwrap())
        .unwrap();
    assert_eq!(place.room.to_string(), scene.channel);
}

#[tokio::test]
async fn somebody_who_may_not_connect_is_refused() {
    let scene = Scene::new().await;
    scene.deny(LOUNGE, CONNECT).await;
    let mut bob = scene.bob.connect().await;

    join(&mut bob, LOUNGE).await;
    let refused = bob.wait_for("voice_disconnected").await;
    let error = bob.wait_for("error").await;

    assert_eq!(refused["reason"], "rejected");
    assert_eq!(error["code"], "voice_connect_forbidden");
}

#[tokio::test]
async fn losing_the_permission_to_speak_mutes_and_getting_it_back_unmutes() {
    let scene = Scene::new().await;
    let mut alice = scene.alice.connect().await;
    let mut bob = scene.bob.connect().await;
    let mut told = scene.media();
    join(&mut bob, &scene.channel).await;
    alice.wait_for("voice_state_update").await;
    assert!(
        matches!(next(&mut told).await, ToMedia::Enter { allowed, .. } if allowed == Allowed::ALL)
    );

    scene.deny(&scene.channel, SPEAK).await;
    let muted = alice.wait_for("voice_permission_muted").await;
    let snapshot = alice.wait_for("space_voice_state").await;
    let allowed = next(&mut told).await;
    scene.change("DELETE FROM channel_overrides").await;
    let unmuted = alice.wait_for("voice_permission_muted").await;

    assert_eq!(
        (&muted["muted"], &unmuted["muted"]),
        (&json!(true), &json!(false))
    );
    let key = format!("{}:{}", scene.space, scene.bob.id);
    assert_eq!(snapshot["spaceVoiceStates"][key]["permissionMuted"], true);
    assert!(
        matches!(allowed, ToMedia::Allow { allowed, .. } if !allowed.speak && !allowed.camera && allowed.hear)
    );
}

#[rstest::rstest]
#[case::enter(CONNECT)]
#[case::see(VIEW_CHANNEL)]
#[tokio::test]
async fn whoever_may_not_be_in_a_channel_any_more_leaves_its_call(#[case] denied: u64) {
    let scene = Scene::new().await;
    let mut alice = scene.alice.connect().await;
    let mut bob = scene.bob.connect().await;
    join(&mut alice, &scene.channel).await;
    alice.wait_for("voice_state_update").await;
    join(&mut bob, &scene.channel).await;
    alice.wait_for("voice_state_update").await;

    scene.deny(&scene.channel, denied).await;

    let left = alice.wait_for("voice_state_update").await;
    assert_eq!(
        (&left["userId"], &left["action"]),
        (&json!(scene.bob.id), &json!("leave"))
    );
    bob.wait_for("voice_disconnected").await;
    let there = scene
        .server
        .app
        .voice
        .people_in(scene.channel.parse().unwrap());
    assert_eq!(there, [scene.alice.id.parse().unwrap()]);
}

#[tokio::test]
async fn nobody_speaks_in_the_channel_for_people_who_are_away() {
    let scene = Scene::new().await;
    scene
        .change(&format!(
            "UPDATE spaces SET afk_channel_id = {LOUNGE} WHERE id = {}",
            scene.space
        ))
        .await;
    let mut alice = scene.alice.connect().await;

    join(&mut alice, LOUNGE).await;
    let muted = alice.wait_for("voice_permission_muted").await;

    assert_eq!(
        (&muted["userId"], &muted["muted"]),
        (&json!(scene.alice.id), &json!(true))
    );
}

#[tokio::test]
async fn a_moderator_mutes_and_it_lasts_until_it_is_lifted() {
    let scene = Scene::new().await;
    let mut alice = scene.alice.connect().await;
    let mut bob = scene.bob.connect().await;
    let mute =
        |muted: bool| json!({ "type": "voice_space_mute", "userId": scene.bob.id, "muted": muted });
    join(&mut bob, &scene.channel).await;
    alice.wait_for("voice_state_update").await;

    alice.send(&mute(true)).await;
    let muted = bob.wait_for("voice_space_muted").await;
    bob.send(&json!({ "type": "voice_leave" })).await;
    join(&mut bob, LOUNGE).await;
    let still_muted = bob.wait_for("voice_space_muted").await;
    alice.send(&mute(false)).await;
    let unmuted = bob.wait_for("voice_space_muted").await;

    assert_eq!(
        [&muted["muted"], &still_muted["muted"], &unmuted["muted"]],
        [&json!(true), &json!(true), &json!(false)]
    );
    assert_eq!(still_muted["channelId"], LOUNGE);
}

#[tokio::test]
async fn others_see_what_a_moderator_imposed_whatever_the_client_says() {
    let scene = Scene::new().await;
    let mut alice = scene.alice.connect().await;
    let mut bob = scene.bob.connect().await;
    join(&mut bob, &scene.channel).await;
    alice.wait_for("voice_state_update").await;
    alice
        .send(&json!({ "type": "voice_space_deafen", "userId": scene.bob.id, "deafened": true }))
        .await;
    bob.wait_for("voice_space_deafened").await;

    bob.send(&json!({
        "type": "voice_status", "isMuted": false, "isDeafened": false, "isCameraOn": false, "isScreenSharing": false,
    }))
    .await;
    let status = alice.wait_for("voice_status_update").await;

    assert_eq!(status["isDeafened"], true);
}

#[tokio::test]
async fn only_somebody_who_may_and_outranks_moderates() {
    let scene = Scene::new().await;
    let carol = scene.server.person("carol").await;
    scene.server.join(&carol, &scene.space).await;
    let mut bob = scene.bob.connect().await;
    let mut carols = carol.connect().await;
    join(&mut carols, &scene.channel).await;
    bob.wait_for("voice_state_update").await;
    let throw_out = json!({ "type": "voice_disconnect", "userId": carol.id });

    bob.send(&throw_out).await;
    let without_permission = bob.wait_for("error").await;
    scene
        .change(&format!(
            "INSERT INTO member_roles (space_id, user_id, role_id)
             VALUES ({space}, {}, {MODERATORS}), ({space}, {}, {MODERATORS})",
            scene.bob.id,
            carol.id,
            space = scene.space,
        ))
        .await;
    bob.send(&throw_out).await;
    let same_rank = bob.wait_for("error").await;

    assert_eq!(without_permission["code"], "missing_permission");
    assert_eq!(same_rank["code"], "role_hierarchy");
}

#[tokio::test]
async fn somebody_is_moved_with_what_they_chose_and_without_camera() {
    let scene = Scene::new().await;
    let mut alice = scene.alice.connect().await;
    let mut bob = scene.bob.connect().await;
    let mut told = scene.media();
    join(&mut bob, &scene.channel).await;
    bob.send(&json!({
        "type": "voice_status", "isMuted": true, "isDeafened": false, "isCameraOn": true, "isScreenSharing": false,
    }))
    .await;
    alice.wait_for("voice_status_update").await;
    let ToMedia::Enter { peer: before, .. } = next(&mut told).await else {
        panic!("the media server was not told")
    };

    alice
        .send(&json!({ "type": "voice_move", "userId": scene.bob.id, "targetChannelId": LOUNGE }))
        .await;
    let roster = alice.wait_for("voice_roster_move").await;
    let status = alice.wait_for("voice_status_update").await;
    let moved = bob.wait_for("voice_moved").await;

    assert_eq!(
        (&roster["oldChannelId"], &roster["newChannelId"]),
        (&json!(scene.channel), &json!(LOUNGE))
    );
    assert_eq!(moved["newChannelId"], LOUNGE);
    assert_eq!(
        (&status["isMuted"], &status["isCameraOn"]),
        (&json!(true), &json!(false))
    );
    assert_eq!(next(&mut told).await, ToMedia::Leave { peer: before });
    assert!(
        matches!(next(&mut told).await, ToMedia::Enter { peer, room, .. } if peer != before && room.to_string() == LOUNGE)
    );
}

#[tokio::test]
async fn whoever_leaves_the_space_leaves_its_calls() {
    let scene = Scene::new().await;
    let mut alice = scene.alice.connect().await;
    let mut bob = scene.bob.connect().await;
    join(&mut bob, &scene.channel).await;
    alice.wait_for("voice_state_update").await;

    scene
        .change(&format!(
            "DELETE FROM space_members WHERE user_id = {}",
            scene.bob.id
        ))
        .await;
    let left = alice.wait_for("voice_state_update").await;
    bob.wait_for("voice_disconnected").await;

    assert_eq!(left["action"], "leave");
}

#[tokio::test]
async fn a_call_goes_on_while_a_connection_is_back_in_time() {
    let scene = Scene::new().await;
    let mut alice = scene.alice.connect().await;
    let mut bob = scene.bob.connect().await;
    join(&mut bob, &scene.channel).await;
    alice.wait_for("voice_state_update").await;
    let (session, seen) = (bob.ready["session"].clone(), bob.seen);

    bob.cut();
    let mut bob = Socket::open(scene.server.address).await;
    bob.send(
        &json!({ "type": "resume", "token": scene.bob.token, "session": session, "seen": seen }),
    )
    .await;
    bob.wait_for("resumed").await;

    assert!(!kinds(&alice.drain().await).contains(&"voice_state_update"));
    bob.send(&json!({ "type": "voice_leave" })).await;
    assert_eq!(
        alice.wait_for("voice_state_update").await["action"],
        "leave"
    );
}

#[tokio::test]
async fn what_a_client_asks_of_its_media_is_handed_on_and_answered() {
    let scene = Scene::new().await;
    let mut bob = scene.bob.connect().await;
    let mut told = scene.media();
    join(&mut bob, &scene.channel).await;
    let ToMedia::Enter { peer, .. } = next(&mut told).await else {
        panic!("the media server was not told")
    };

    bob.send(&json!({
        "type": "voice_media", "id": 7, "request": { "type": "restart", "direction": "send" },
    }))
    .await;
    let asked = next(&mut told).await;
    scene.server.app.heard_from_media(FromMedia::Tell {
        peer,
        event: MediaEvent::Answer {
            id: 7,
            data: Some(json!({ "iceLite": true })),
            error: None,
        },
    });
    let answer = bob.wait_for("voice_media").await;

    assert!(
        matches!(asked, ToMedia::Ask { id: 7, request: MediaRequest::Restart { .. }, peer: asking } if asking == peer)
    );
    assert_eq!(
        (&answer["event"], &answer["id"], &answer["data"]["iceLite"]),
        (&json!("answer"), &json!(7), &json!(true))
    );
}

#[tokio::test]
async fn a_media_server_that_starts_again_gets_everybody_who_is_in_a_call() {
    let scene = Scene::new().await;
    let mut bob = scene.bob.connect().await;
    join(&mut bob, &scene.channel).await;
    let without = bob.wait_for("voice_media").await;

    let mut told = scene.media();
    let entered = next(&mut told).await;
    scene.server.app.media_stopped();
    let stopped = bob.wait_for("voice_media").await;

    assert_eq!(without["event"], "unavailable");
    assert!(
        matches!(entered, ToMedia::Enter { user_id, .. } if user_id.to_string() == scene.bob.id)
    );
    assert_eq!(stopped["event"], "unavailable");
}

#[tokio::test]
async fn a_direct_call_rings_is_answered_and_leaves_a_message() {
    let scene = Scene::new().await;
    let dm = scene.dm().await;
    let mut alice = scene.alice.connect().await;
    let mut bob = scene.bob.connect().await;

    alice
        .send(&json!({ "type": "dm_call_start", "dmChannelId": dm }))
        .await;
    // Bob had closed the conversation. It has to be there before it rings.
    let reopened = bob.wait_for("dm_channel_created").await;
    let ringing = bob.wait_for("dm_message_created").await;
    let incoming = bob.wait_for("dm_call_incoming").await;
    bob.send(&json!({ "type": "dm_call_accept", "dmChannelId": dm }))
        .await;
    let accepted = alice.wait_for("dm_call_accepted").await;
    alice.wait_for("dm_message_updated").await;
    alice
        .send(&json!({ "type": "dm_call_end", "dmChannelId": dm }))
        .await;
    let waiting = bob.wait_for("dm_call_waiting").await;
    bob.send(&json!({ "type": "dm_call_end", "dmChannelId": dm }))
        .await;
    bob.wait_for("dm_call_ended").await;
    let ended = alice.wait_for("dm_message_updated").await;

    let content = |message: &Value| -> Value {
        serde_json::from_str(message["message"]["content"].as_str().unwrap()).unwrap()
    };
    assert_eq!(reopened["dmChannel"]["id"], json!(dm));
    assert_eq!(content(&ringing)["status"], "ringing");
    assert_eq!(
        (&incoming["callerId"], &incoming["callerName"]),
        (&json!(scene.alice.id), &json!("alice"))
    );
    assert_eq!(accepted["answeredByUserId"], json!(scene.bob.id));
    assert!(waiting["endsAt"].is_i64());
    assert_eq!(content(&ended)["status"], "ended");
    assert!(content(&ended)["connectedAt"].is_i64());
}

#[tokio::test]
async fn who_comes_into_a_group_hears_its_call_and_who_is_removed_leaves_it() {
    let server = TestServer::start().await;
    let (alice, bob, carol) = three(&server).await;
    let dave = server.person("dave").await;
    let dm = group(&server, &alice, &[&bob, &dave]).await;
    befriend(&server, &alice, &[&carol]).await;
    let (mut first, mut second) = (alice.connect().await, bob.connect().await);
    let mut third = carol.connect().await;
    first
        .send(&json!({ "type": "dm_call_start", "dmChannelId": dm }))
        .await;
    second.wait_for("dm_call_incoming").await;
    second
        .send(&json!({ "type": "dm_call_accept", "dmChannelId": dm }))
        .await;
    first.wait_for("dm_call_accepted").await;

    alice
        .post(
            &format!("/api/dm/{dm}/members"),
            &json!({ "userId": carol.id }),
        )
        .await
        .ok();
    let incoming = third.wait_for("dm_call_incoming").await;
    alice
        .delete(&format!("/api/dm/{dm}/members/{}", bob.id))
        .await
        .ok();
    second.wait_for("dm_channel_closed").await;

    assert_eq!(incoming["dmChannelId"], json!(dm));
    let conversation = dm.parse().unwrap();
    let alice_id: UserId = alice.id.parse().unwrap();
    assert_eq!(server.app.voice.people_in(conversation), [alice_id]);
}

#[tokio::test]
async fn declining_a_call_ends_it_for_both() {
    let scene = Scene::new().await;
    let dm = scene.dm().await;
    let mut alice = scene.alice.connect().await;
    let mut bob = scene.bob.connect().await;

    alice
        .send(&json!({ "type": "dm_call_start", "dmChannelId": dm }))
        .await;
    bob.wait_for("dm_call_incoming").await;
    bob.send(&json!({ "type": "dm_call_reject", "dmChannelId": dm }))
        .await;
    alice.wait_for("dm_call_rejected").await;
    bob.send(&json!({ "type": "dm_call_accept", "dmChannelId": dm }))
        .await;
    let error = bob.wait_for("error").await;

    assert_eq!(
        (&error["code"], &error["dmChannelId"]),
        (&json!("dm_call_not_found"), &json!(dm))
    );
}

#[tokio::test]
async fn declining_on_one_device_does_not_end_a_call_answered_on_another() {
    let scene = Scene::new().await;
    let dm = scene.dm().await;
    let mut alice = scene.alice.connect().await;
    let mut phone = scene.bob.connect().await;
    let mut computer = scene.bob.connect().await;
    alice
        .send(&json!({ "type": "dm_call_start", "dmChannelId": dm }))
        .await;
    phone.wait_for("dm_call_incoming").await;
    computer
        .send(&json!({ "type": "dm_call_accept", "dmChannelId": dm }))
        .await;
    alice.wait_for("dm_call_accepted").await;

    phone
        .send(&json!({ "type": "dm_call_reject", "dmChannelId": dm }))
        .await;
    phone.drain().await;

    let ids = scene.server.app.voice.people_in(dm.parse().unwrap());
    assert_eq!(ids.len(), 2);
}

#[tokio::test]
async fn an_unanswered_call_ends_when_the_caller_starts_another_or_joins_a_channel() {
    let scene = Scene::new().await;
    let dm = scene.dm().await;
    let mut alice = scene.alice.connect().await;
    let mut bob = scene.bob.connect().await;

    alice
        .send(&json!({ "type": "dm_call_start", "dmChannelId": dm }))
        .await;
    bob.wait_for("dm_call_incoming").await;
    join(&mut alice, &scene.channel).await;

    assert_eq!(
        bob.wait_for("dm_call_ended").await["dmChannelId"],
        json!(dm)
    );
}

#[tokio::test]
async fn a_bot_sits_in_several_channels_and_is_muted_in_one() {
    let scene = Scene::new().await;
    let mut alice = scene.alice.connect().await;
    let mut bob = scene.bob.connect().await;
    bob.send(&json!({ "type": "bot_voice_join", "channelId": LOUNGE }))
        .await;
    let refused = bob.wait_for("error").await;
    let (app, bot) = (
        scene.server.app.clone(),
        scene.bob.id.parse::<veyvox_domain::ids::UserId>().unwrap(),
    );
    let made = scene.server.app.store.write(move |write| {
        write.execute("UPDATE users SET is_bot = 1 WHERE id = ?1", [bot])?;
        app.facts.refresh_account(write, bot)
    });
    made.await.unwrap();

    for channel in [scene.channel.as_str(), LOUNGE] {
        bob.send(&json!({ "type": "bot_voice_join", "channelId": channel }))
            .await;
        alice.wait_for("voice_state_update").await;
    }
    alice
        .send(&json!({
            "type": "voice_space_mute", "userId": scene.bob.id, "muted": true, "channelId": LOUNGE,
        }))
        .await;
    let muted = alice.wait_for("voice_space_muted").await;
    let ready = scene.alice.connect().await.ready;

    assert_eq!(refused["code"], "bot_account_required");
    assert_eq!(
        (&muted["channelId"], &muted["botSeat"]),
        (&json!(LOUNGE), &json!(true))
    );
    let key = format!("{}:{}:{LOUNGE}", scene.space, scene.bob.id);
    assert_eq!(
        ready["spaceVoiceStates"],
        json!({ key: { "spaceMuted": true, "spaceDeafened": false, "permissionMuted": false } })
    );

    // The program of the bot started again, before the server noticed that it ended.
    let mut told = scene.media();
    while told.try_recv().is_ok() {}
    let mut again = scene.bob.connect().await;
    again
        .send(&json!({ "type": "bot_voice_join", "channelId": LOUNGE }))
        .await;
    assert!(matches!(next(&mut told).await, ToMedia::Leave { .. }));
    assert!(matches!(next(&mut told).await, ToMedia::Enter { .. }));
}

#[tokio::test]
async fn a_call_the_server_did_not_see_the_end_of_was_interrupted() {
    let scene = Scene::new().await;
    let dm = scene.dm().await;
    let mut alice = scene.alice.connect().await;
    alice
        .send(&json!({ "type": "dm_call_start", "dmChannelId": dm }))
        .await;
    alice.wait_for("dm_message_created").await;

    // Another one with the same database is the server after a crash.
    let store = Store::open(
        &scene.server.directory.path().join("veyvox.db"),
        &Options::default(),
    )
    .unwrap();
    let app = App::open(store, scene.server.app.settings.clone())
        .await
        .unwrap();

    let content = app.store.read(|connection| {
        connection
            .query_row(
                "SELECT content FROM messages WHERE type = 'system'",
                [],
                |row| row.get::<_, String>(0),
            )
            .map_err(StoreError::from)
    });
    let content: Value = serde_json::from_str(&content.await.unwrap()).unwrap();
    assert_eq!(content["status"], "interrupted");
}
