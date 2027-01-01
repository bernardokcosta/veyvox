//! A small world for tests, also those of the user interface.

#![expect(
    missing_docs,
    clippy::missing_panics_doc,
    clippy::unwrap_used,
    reason = "only for tests"
)]

use serde_json::{Value, json};
use veyvox_domain::ids::{ConversationId, SpaceId, UserId};
use veyvox_protocol::ServerEvent;

use super::{Need, World};

pub const ME: UserId = UserId::new(1);
pub const BOB: UserId = UserId::new(2);
pub const SPACE: SpaceId = SpaceId::new(10);
pub const GENERAL: ConversationId = ConversationId::new(20);
pub const VOICE: ConversationId = ConversationId::new(21);
/// In milliseconds since 1970.
pub const NOW: i64 = 1_000_000;
pub const TALK: ConversationId = ConversationId::new(30);

#[must_use]
pub fn user(id: u64) -> Value {
    json!({
        "id": id.to_string(), "username": format!("user{id}"), "displayName": null,
        "avatar": null, "banner": null, "accentColor": null, "avatarColor": null, "bio": null,
        "status": "online", "customStatus": null, "isAdmin": false, "isBot": false,
        "discoverable": false, "profileUpdatedAt": 0, "createdAt": 0,
    })
}

#[must_use]
pub fn role(id: u64, position: i64) -> Value {
    json!({
        "id": id.to_string(), "spaceId": "10", "name": format!("role{id}"), "color": "#ffffff",
        "position": position, "isEveryone": id == 10, "mentionable": false, "hoisted": false,
        "createdAt": 0,
    })
}

#[must_use]
pub fn member(id: u64, roles: &[Value]) -> Value {
    json!({
        "spaceId": "10", "userId": id.to_string(), "nickname": null, "joinedAt": 0,
        "user": user(id), "roles": roles,
    })
}

#[must_use]
pub fn channel(id: ConversationId, kind: &str, position: i64, category: Option<&str>) -> Value {
    json!({
        "id": id, "spaceId": "10", "name": format!("channel{id}"), "type": kind, "topic": null,
        "position": position, "categoryId": category, "isPrivate": false, "createdAt": 0,
    })
}

#[must_use]
pub fn category(id: &str, position: i64) -> Value {
    json!({
        "id": id, "spaceId": "10", "name": id, "position": position, "isPrivate": false,
        "createdAt": 0,
    })
}

#[must_use]
pub fn with(mut value: Value, fields: Value) -> Value {
    let Value::Object(fields) = fields else {
        unreachable!("fields are an object");
    };
    value.as_object_mut().unwrap().extend(fields);
    value
}

#[must_use]
pub fn space(channels: &[Value]) -> Value {
    json!({
        "id": "10", "name": "Team", "icon": null, "banner": null, "avatarColor": null,
        "ownerId": "2", "ownerTitle": null,
        "ownerDisplay": {
            "hoisted": false, "color": null, "colorOverridesRoles": false, "crown": true,
            "mentionable": true,
        },
        "inviteCode": null, "visibility": "private", "description": null, "afkChannelId": null,
        "afkTimeoutSeconds": 300, "createdAt": 0,
        "channels": channels, "categories": [category("40", 1), category("41", 0)],
        "members": [member(1, &[role(10, 0), role(11, 1)]), member(2, &[role(10, 0)])],
        "roles": [role(10, 0), role(11, 1)], "myPermissions": "0",
    })
}

#[must_use]
pub fn conversation(id: ConversationId, last: Option<u64>) -> Value {
    json!({
        "id": id, "ownerId": null, "createdAt": 0, "members": [user(1), user(2)],
        "lastMessage": last.map(|message| json!({
            "id": message.to_string(), "dmChannelId": id, "userId": "2", "content": "hi",
            "createdAt": message, "type": "user",
        })),
        "name": null, "icon": null, "metadataUpdatedAt": 0,
    })
}

/// A world with a space, a conversation, and one unread message in its first channel.
#[must_use]
pub fn world() -> World {
    let general = with(
        channel(GENERAL, "text", 0, None),
        json!({ "lastMessageId": "100", "myPermissions": "1" }),
    );
    let ready = json!({
        "user": with(user(1), json!({ "showActivity": true, "errorReports": true, "developerMode": true })),
        "spaces": [space(&[general, channel(VOICE, "voice", 1, Some("40"))])],
        "dmChannels": [conversation(TALK, Some(90))], "folders": [], "spaceLayout": null,
        "sidebarDms": [],
        "readStates": [
            { "channelId": GENERAL, "lastReadMessageId": "99" },
            { "channelId": TALK, "lastReadMessageId": "90" },
        ],
        "unreadCounts": { "20": 1, "30": 0 }, "unreadMentionCounts": { "20": 0 },
        "voiceStates": { "21": ["2"] }, "voiceChannelElapsedSeconds": { "21": 60 },
        "voiceUserStates": { "2": {
            "isMuted": false, "isDeafened": false, "isCameraOn": true, "isScreenSharing": false,
        }},
        "spaceVoiceStates": { "10:2": {
            "spaceMuted": true, "spaceDeafened": false, "permissionMuted": false,
        }},
        "activeCalls": [], "userActivities": {}, "supportsPoke": true, "supportsGames": true,
        "supportsSendKeys": true,
    });
    World::new(serde_json::from_value(ready).unwrap(), NOW)
}

/// Something the server says.
pub fn hear(world: &mut World, event: Value) -> Vec<Need> {
    world.apply(serde_json::from_value::<ServerEvent>(event).unwrap())
}
