use dioxus::prelude::*;
use rstest::rstest;
use serde_json::{Value, json};
use veyvox_locale::{Catalog, Language};

use super::*;
use crate::Goal;

pub(crate) const GENERAL: ConversationId = ConversationId::new(20);
pub(crate) const TALK: ConversationId = ConversationId::new(30);
pub(crate) const GROUP: ConversationId = ConversationId::new(31);

fn user(id: u64, name: &str) -> Value {
    json!({
        "id": id.to_string(), "username": name.to_lowercase(), "displayName": name,
        "avatar": null, "banner": null, "accentColor": null, "avatarColor": null, "bio": null,
        "status": "online", "customStatus": null, "isAdmin": false, "isBot": false,
        "discoverable": false, "profileUpdatedAt": 0, "createdAt": 0,
    })
}

fn member(id: u64, name: &str, nickname: Option<&str>) -> Value {
    json!({
        "spaceId": "10", "userId": id.to_string(), "nickname": nickname, "joinedAt": 0,
        "user": user(id, name), "roles": [],
    })
}

fn conversation(id: ConversationId, group: Option<&str>) -> Value {
    json!({
        "id": id, "ownerId": group.map(|_| "2"), "createdAt": 0,
        "members": [user(1, "Olle"), user(2, "Bob")], "lastMessage": null, "name": group,
        "icon": null, "metadataUpdatedAt": 0,
    })
}

/// Somebody with a space, a conversation with one person, and a group.
pub(crate) fn world(status: &str) -> World {
    let mut me = user(1, "Olle");
    me["status"] = json!(status);
    me["showActivity"] = json!(true);
    me["developerMode"] = json!(false);
    let space = json!({
        "id": "10", "name": "Team", "icon": null, "banner": null, "avatarColor": null,
        "ownerId": "2", "ownerTitle": null,
        "ownerDisplay": {
            "hoisted": false, "color": null, "colorOverridesRoles": false, "crown": true,
            "mentionable": true,
        },
        "inviteCode": null, "visibility": "private", "description": null, "afkChannelId": null,
        "afkTimeoutSeconds": 300, "createdAt": 0, "categories": [], "myPermissions": "0",
        "channels": [{
            "id": GENERAL, "spaceId": "10", "name": "general", "type": "text", "topic": null,
            "position": 0, "categoryId": null, "isPrivate": false, "createdAt": 0,
            "myPermissions": "1",
        }],
        "members": [member(1, "Olle", None), member(2, "Bob", Some("Bobby"))],
        "roles": [{
            "id": "11", "spaceId": "10", "name": "crew", "color": "#ffffff", "position": 1,
            "isEveryone": false, "mentionable": true, "hoisted": false, "createdAt": 0,
        }],
    });
    let ready = json!({
        "user": me, "spaces": [space], "folders": [], "spaceLayout": null, "sidebarDms": [],
        "dmChannels": [conversation(TALK, None), conversation(GROUP, Some("Trip"))],
        "readStates": [], "unreadCounts": {}, "unreadMentionCounts": {}, "voiceStates": {},
        "voiceChannelElapsedSeconds": {}, "voiceUserStates": {}, "spaceVoiceStates": {},
        "activeCalls": [], "userActivities": {}, "supportsPoke": true, "supportsGames": true,
        "supportsSendKeys": true,
    });
    World::new(serde_json::from_value(ready).unwrap(), 0)
}

fn posted(place: ConversationId, fields: &Value) -> Update {
    let direct = (place != GENERAL).then_some(place);
    let mut message = json!({
        "id": "200", "channelId": place, "dmChannelId": direct, "userId": "2",
        "replyToId": null, "content": "hi", "type": "user", "editedAt": null, "createdAt": 1,
        "user": user(2, "Bob"), "attachments": [], "embeds": [], "reactions": [],
    });
    let own = message.as_object_mut().unwrap();
    own.extend(fields.as_object().unwrap().clone());
    let kind = direct.map_or("message_created", |_| "dm_message_created");
    event(json!({ "type": kind, "message": message }))
}

fn event(event: Value) -> Update {
    Update::Event(Box::new(serde_json::from_value(event).unwrap()))
}

/// Somebody who does something else.
const AWAY: Scene = Scene {
    has_attention: false,
    open: Some(TALK),
    since_ms: Some(0),
    now_ms: 5000,
};
/// Somebody who reads the direct conversation.
const THERE: Scene = Scene {
    has_attention: true,
    ..AWAY
};

fn alert(update: &Update, world: &World, scene: Scene, settings: &Settings) -> Option<Alert> {
    let dom = VirtualDom::new(|| rsx! {});
    dom.in_scope(ScopeId::ROOT, || {
        let texts = Texts(Signal::new(Catalog::load(Language::En)));
        Alert::of(update, world, scene, settings, texts)
    })
}

fn notice(update: &Update) -> Notice {
    let alert = alert(update, &world("online"), AWAY, &Settings::default());
    alert.unwrap().notice.unwrap()
}

#[rstest]
#[case::away(AWAY, true, true)]
#[case::reading_it(THERE, false, false)]
#[case::reading_something_else(Scene { open: Some(GENERAL), ..THERE }, false, true)]
#[case::just_started(Scene { now_ms: 999, ..AWAY }, false, false)]
#[case::not_started(Scene { since_ms: None, ..AWAY }, false, false)]
fn whoever_sees_a_message_is_not_told_of_it(
    #[case] scene: Scene,
    #[case] has_notice: bool,
    #[case] has_sound: bool,
) {
    let update = posted(TALK, &json!({}));

    let alert = alert(&update, &world("online"), scene, &Settings::default()).unwrap_or_default();

    assert_eq!(alert.notice.is_some(), has_notice);
    assert_eq!(alert.cue.is_some(), has_sound);
}

#[test]
fn nobody_is_disturbed_who_does_not_want_it() {
    let settings = Settings::default();
    let world = world("dnd");

    let call = json!({
        "type": "dm_call_incoming", "dmChannelId": TALK, "callerId": "2", "callerName": "Bob",
    });
    assert_eq!(
        alert(&posted(TALK, &json!({})), &world, AWAY, &settings),
        None
    );
    assert_eq!(alert(&event(call), &world, AWAY, &settings), None);
}

#[test]
fn a_device_without_notifications_still_makes_sounds() {
    let settings = Settings {
        without_notices: true,
        ..Settings::default()
    };

    let alert = alert(&posted(TALK, &json!({})), &world("online"), AWAY, &settings).unwrap();

    assert_eq!((alert.notice, alert.cue), (None, Some(Cue::Message)));
}

#[test]
fn a_sound_with_every_message_is_no_notification_for_every_message() {
    let settings = Settings {
        every_message_sounds: true,
        ..Settings::default()
    };
    let update = posted(GENERAL, &json!({}));

    let told = alert(&update, &world("online"), AWAY, &settings).unwrap();
    assert_eq!((told.notice, told.cue), (None, Some(Cue::Message)));
    assert_eq!(
        alert(&update, &world("online"), AWAY, &Settings::default()),
        None
    );
}

#[rstest]
#[case::a_channel(GENERAL, "Bobby (#general, Team)")]
#[case::one_person(TALK, "Bob")]
#[case::a_group(GROUP, "Bob (Trip)")]
fn a_notification_says_who_wrote_and_where(#[case] place: ConversationId, #[case] title: &str) {
    let notice = notice(&posted(place, &json!({ "content": "<@1>" })));

    assert_eq!(notice.title, title);
    assert_eq!(notice.about.goal(), Some(Goal::Conversation(place)));
}

#[rstest]
#[case::markdown("**hi** <@1>, see [this]", "hi @Olle, see this")]
#[case::emojis("on fire :heart_on_fire:", "on fire ❤️‍🔥")]
#[case::code("type `:smile:` for :smile:", "type :smile: for 😄")]
#[case::nobody("<@99>", "@Unknown User")]
fn a_message_reads_as_it_is_shown(#[case] content: &str, #[case] text: &str) {
    assert_eq!(
        notice(&posted(TALK, &json!({ "content": content }))).text,
        text
    );
}

#[test]
fn roles_are_named_in_a_channel() {
    let content = json!({ "content": "<@1> <@&11> <@&12> <@&owner> @here" });

    let text = notice(&posted(GENERAL, &content)).text;

    assert_eq!(text, "@Olle @crew @Unknown Role @Owner @here");
}

#[test]
fn a_message_without_text_and_a_long_one_fit_into_a_line() {
    let long = "ä".repeat(300);

    assert_eq!(
        notice(&posted(TALK, &json!({ "content": long })))
            .text
            .chars()
            .count(),
        100
    );
    let empty = notice(&posted(TALK, &json!({ "content": null }))).text;
    assert_ne!(empty, "");
}

#[test]
fn a_call_rings_once_and_its_line_says_nothing() {
    let line = json!({
        "type": "system",
        "content": json!({
            "event": "call_history", "startedAt": 0, "connectedAt": null, "endedAt": null,
            "status": "ringing",
        }).to_string(),
    });
    let line = alert(
        &posted(TALK, &line),
        &world("online"),
        AWAY,
        &Settings::default(),
    );
    assert!(line.unwrap().notice.is_none());

    let call = |caller: &str| {
        event(json!({
            "type": "dm_call_incoming", "dmChannelId": TALK, "callerId": "2",
            "callerName": caller,
        }))
    };
    let first = notice(&call("Bob"));
    assert!(first.text.contains("Bob"));
    assert_eq!(first.about.goal(), Some(Goal::Conversation(TALK)));

    let mut known = Some(world("online"));
    let _ = call("Bob").apply(&mut known, 0);
    let second = alert(&call("Carol"), &known.unwrap(), AWAY, &Settings::default());
    assert_eq!(second, None);
}

#[test]
fn somebody_who_asks_to_be_friends_leads_to_the_friends() {
    let request = json!({
        "type": "friend_request_received",
        "request": {
            "id": "1", "fromId": "2", "toId": "1", "status": "pending", "createdAt": 0,
            "user": user(2, "Bob"),
        },
    });

    let notice = notice(&event(request));

    assert_eq!(notice.title, "Friend request");
    assert_eq!(notice.text, "Bob wants to be your friend");
    assert_eq!(notice.about.goal(), Some(Goal::Friends));
}
