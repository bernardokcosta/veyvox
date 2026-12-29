use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use veyvox_domain::ids::{CategoryId, ConversationId, ItemId, MessageId, SpaceId, UserId};

use crate::soundboard::Sound;
use crate::{
    ActiveCall, Activity, Bookmark, BookmarkKind, Category, Channel, DmChannel, Embed, ErrorBody,
    Friend, FriendRequest, FullSpace, JoinRequest, Member, Message, NotificationSetting, Reaction,
    ReadState, Space, SpaceFolder, SpaceLayout, Status, User, VoiceAction, VoiceEnd,
    VoiceRestriction, VoiceStatus,
    commands::EphemeralReply,
    media::{MediaEvent, MediaRequest},
};

/// What a client says over the WebSocket.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(
    tag = "type",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
#[expect(missing_docs, reason = "specified in docs/systems/websocket.md")]
pub enum ClientEvent {
    /// The first thing it says.
    Auth {
        token: String,
        /// Whether to keep the session for a while when the connection breaks.
        #[serde(default)]
        #[cfg_attr(feature = "typescript", ts(optional = nullable))]
        resumable: bool,
    },
    /// The first thing it says after its connection broke: go on after `seen` events.
    Resume {
        token: String,
        session: String,
        seen: u64,
    },
    /// Answered with `pong`. `seen` lets the server forget what arrived.
    Ping {
        #[serde(default)]
        #[cfg_attr(feature = "typescript", ts(optional = nullable))]
        seen: Option<u64>,
    },
    MessageCreate {
        channel_id: ConversationId,
        content: String,
        #[serde(default)]
        #[cfg_attr(feature = "typescript", ts(optional = nullable))]
        reply_to_id: Option<MessageId>,
    },
    MessageEdit {
        message_id: MessageId,
        content: String,
    },
    MessageDelete {
        message_id: MessageId,
    },
    ChannelPoke {
        channel_id: ConversationId,
        target_user_id: UserId,
    },
    TypingStart {
        channel_id: ConversationId,
    },
    DmMessageCreate {
        dm_channel_id: ConversationId,
        #[serde(default)]
        #[cfg_attr(feature = "typescript", ts(optional = nullable))]
        content: Option<String>,
        #[serde(default)]
        #[cfg_attr(feature = "typescript", ts(optional = nullable))]
        attachments: Vec<String>,
        #[serde(default)]
        #[cfg_attr(feature = "typescript", ts(optional = nullable))]
        reply_to_id: Option<MessageId>,
    },
    DmMessageEdit {
        message_id: MessageId,
        content: String,
    },
    DmMessageDelete {
        message_id: MessageId,
    },
    DmTypingStart {
        dm_channel_id: ConversationId,
    },
    ReactionAdd {
        message_id: MessageId,
        emoji: String,
    },
    ReactionRemove {
        message_id: MessageId,
        emoji: String,
    },
    ChannelAck {
        channel_id: ConversationId,
        message_id: MessageId,
    },
    MarkUnread {
        channel_id: ConversationId,
        message_id: MessageId,
    },
    /// Asks how much is unread, after something the client cannot count itself.
    UnreadCount {
        channel_ids: Vec<ConversationId>,
    },
    PresenceUpdate {
        status: Status,
    },
    ActivityUpdate {
        #[cfg_attr(feature = "typescript", ts(as = "Vec<Activity>"))]
        activities: Vec<Value>,
    },
    VoiceJoin {
        channel_id: ConversationId,
    },
    VoiceLeave {},
    #[cfg_attr(
        feature = "typescript",
        ts(
            type = "{ type: 'voice_status' } & Omit<VoiceStatus, 'game'> & { game?: Omit<VoiceGame, 'name'> }"
        )
    )]
    VoiceStatus {
        #[serde(flatten)]
        status: VoiceStatus,
    },
    VoiceSpaceMute {
        user_id: UserId,
        muted: bool,
        #[serde(default)]
        #[cfg_attr(feature = "typescript", ts(optional = nullable))]
        channel_id: Option<ConversationId>,
    },
    VoiceSpaceDeafen {
        user_id: UserId,
        deafened: bool,
        #[serde(default)]
        #[cfg_attr(feature = "typescript", ts(optional = nullable))]
        channel_id: Option<ConversationId>,
    },
    VoiceMove {
        user_id: UserId,
        target_channel_id: ConversationId,
    },
    VoiceDisconnect {
        user_id: UserId,
        #[serde(default)]
        #[cfg_attr(feature = "typescript", ts(optional = nullable))]
        channel_id: Option<ConversationId>,
    },
    /// Something about sound and pictures. `id` comes back with the answer.
    VoiceMedia {
        id: u32,
        request: MediaRequest,
    },
    BotVoiceJoin {
        channel_id: ConversationId,
    },
    BotVoiceLeave {
        channel_id: ConversationId,
    },
    /// What a bot plays in a channel it is in.
    BotVoiceSound {
        channel_id: ConversationId,
        /// An Opus packet, as base64.
        opus: String,
    },
    DmCallStart {
        dm_channel_id: ConversationId,
    },
    DmCallAccept {
        dm_channel_id: ConversationId,
    },
    DmCallReject {
        dm_channel_id: ConversationId,
    },
    DmCallEnd {
        dm_channel_id: ConversationId,
    },
}

/// What the server says over the WebSocket.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(
    tag = "type",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
#[expect(missing_docs, reason = "specified in docs/systems/websocket.md")]
pub enum ServerEvent {
    /// The first thing it says to a new session.
    Ready(Box<Ready>),
    /// The session goes on; what was missed follows.
    Resumed,
    Pong,
    Error {
        #[serde(flatten)]
        error: Refused,
    },

    MessageCreated {
        message: Message,
    },
    MessageUpdated {
        message: Message,
    },
    MessageDeleted {
        message_id: MessageId,
        channel_id: ConversationId,
    },
    ChannelPoke {
        message: Message,
    },
    MessagePinned {
        channel_id: ConversationId,
        message_id: MessageId,
        pinned_by_id: Option<UserId>,
        created_at: i64,
        system_message: Message,
    },
    MessageUnpinned {
        channel_id: ConversationId,
        message_id: MessageId,
    },
    PinsAck {
        channel_id: ConversationId,
        seen_at: i64,
    },
    Typing {
        channel_id: ConversationId,
        user_id: UserId,
        username: String,
    },
    ReactionAdded {
        message_id: MessageId,
        reaction: Reaction,
    },
    ReactionRemoved {
        message_id: MessageId,
        user_id: UserId,
        emoji: String,
    },
    EmbedsResolved {
        message_id: MessageId,
        channel_id: ConversationId,
        embeds: Vec<Embed>,
    },
    ChannelUnreadCount {
        counts: BTreeMap<ConversationId, u32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "typescript", ts(optional))]
        mention_counts: Option<BTreeMap<ConversationId, u32>>,
    },
    ChannelAck {
        channel_id: ConversationId,
        message_id: MessageId,
    },
    MarkUnread {
        channel_id: ConversationId,
        message_id: MessageId,
    },
    BookmarkAdded {
        #[cfg_attr(feature = "typescript", ts(type = "Bookmark"))]
        bookmark: Box<Bookmark>,
    },
    BookmarkRemoved {
        #[cfg_attr(feature = "typescript", ts(type = "BookmarkKind"))]
        kind: BookmarkKind,
        channel_id: ConversationId,
        message_id: MessageId,
    },

    DmMessageCreated {
        #[cfg_attr(feature = "typescript", ts(type = "Message & { dmChannelId: string }"))]
        message: Message,
    },
    DmMessageUpdated {
        #[cfg_attr(feature = "typescript", ts(type = "Message & { dmChannelId: string }"))]
        message: Message,
    },
    DmMessageDeleted {
        message_id: MessageId,
        dm_channel_id: ConversationId,
    },
    DmTyping {
        dm_channel_id: ConversationId,
        user_id: UserId,
        username: String,
    },
    DmTypingStop {
        dm_channel_id: ConversationId,
        user_id: UserId,
    },
    DmEmbedsResolved {
        message_id: MessageId,
        dm_channel_id: ConversationId,
        embeds: Vec<Embed>,
    },
    DmChannelCreated {
        dm_channel: DmChannel,
    },
    DmChannelClosed {
        dm_channel_id: ConversationId,
    },
    DmChannelUpdated {
        dm_channel_id: ConversationId,
        name: Option<String>,
        icon: Option<String>,
    },
    DmMemberAdded {
        dm_channel_id: ConversationId,
        user: User,
    },
    DmMemberRemoved {
        dm_channel_id: ConversationId,
        user_id: UserId,
    },
    DmOwnerUpdated {
        dm_channel_id: ConversationId,
        new_owner_id: UserId,
    },
    SidebarDmsUpdated {
        dm_channel_ids: Vec<ConversationId>,
    },

    PresenceUpdate {
        user_id: UserId,
        status: Status,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "typescript", ts(optional))]
        activities: Option<Vec<Activity>>,
    },
    UserUpdated {
        user: User,
    },
    FriendRequestReceived {
        request: FriendRequest,
    },
    FriendRequestSent {
        request: FriendRequest,
    },
    FriendRequestAccepted {
        friend: Friend,
        request_id: ItemId,
    },
    FriendRequestCancelled {
        request_id: ItemId,
        user_id: UserId,
    },
    FriendRequestDeclined {
        request_id: ItemId,
        user_id: UserId,
    },
    FriendRemoved {
        user_id: UserId,
    },

    SpaceUpdated {
        space: Space,
    },
    SpaceAccessChanged {
        space_id: SpaceId,
    },
    SpaceLayoutUpdated {
        #[cfg_attr(feature = "typescript", ts(type = "SpaceLayoutItem[]"))]
        layout: SpaceLayout,
        folders: Vec<SpaceFolder>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "typescript", ts(optional))]
        updated_at: Option<i64>,
    },
    MemberJoined {
        space_id: SpaceId,
        member: Member,
    },
    MemberUpdated {
        space_id: SpaceId,
        member: Member,
    },
    MemberLeft {
        space_id: SpaceId,
        user_id: UserId,
    },
    MemberBanned {
        space_id: SpaceId,
        reason: Option<String>,
    },
    JoinRequestReceived {
        request: JoinRequest,
    },
    JoinRequestAccepted {
        request: JoinRequest,
        space: Box<FullSpace>,
    },
    JoinRequestDeclined {
        request: JoinRequest,
    },
    ChannelCreated {
        channel: Channel,
        space_id: SpaceId,
    },
    ChannelUpdated {
        channel: Channel,
        space_id: SpaceId,
    },
    ChannelDeleted {
        channel_id: ConversationId,
        space_id: SpaceId,
    },
    ChannelLayoutUpdated {
        space_id: SpaceId,
        channels: Vec<Channel>,
        categories: Vec<Category>,
    },
    CategoryCreated {
        category: Category,
        space_id: SpaceId,
    },
    CategoryUpdated {
        category: Category,
        space_id: SpaceId,
    },
    CategoryDeleted {
        category_id: CategoryId,
        space_id: SpaceId,
    },
    NotificationSettingsUpdated {
        setting: NotificationSetting,
    },
    InstanceSettingsUpdated {
        space_creation_open: bool,
    },

    VoiceStateUpdate {
        channel_id: ConversationId,
        user_id: UserId,
        #[cfg_attr(feature = "typescript", ts(type = "'join' | 'leave'"))]
        action: VoiceAction,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "typescript", ts(optional))]
        channel_elapsed_seconds: Option<i64>,
    },
    VoiceStatusUpdate {
        user_id: UserId,
        channel_id: ConversationId,
        #[serde(flatten)]
        status: VoiceStatus,
    },
    SpaceVoiceState {
        space_id: SpaceId,
        #[serde(flatten)]
        voice: VoiceSnapshot,
    },
    VoiceSpaceMuted {
        user_id: UserId,
        channel_id: ConversationId,
        space_id: SpaceId,
        muted: bool,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        #[cfg_attr(feature = "typescript", ts(optional = nullable))]
        bot_seat: bool,
    },
    VoiceSpaceDeafened {
        user_id: UserId,
        channel_id: ConversationId,
        space_id: SpaceId,
        deafened: bool,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        #[cfg_attr(feature = "typescript", ts(optional = nullable))]
        bot_seat: bool,
    },
    VoicePermissionMuted {
        user_id: UserId,
        space_id: SpaceId,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "typescript", ts(optional))]
        channel_id: Option<ConversationId>,
        muted: bool,
    },
    VoiceMoved {
        user_id: UserId,
        old_channel_id: ConversationId,
        new_channel_id: ConversationId,
    },
    /// Something about sound and pictures, for the device that is in the call.
    VoiceMedia {
        channel_id: ConversationId,
        #[serde(flatten)]
        event: MediaEvent,
    },
    VoiceRosterMove {
        space_id: SpaceId,
        user_id: UserId,
        old_channel_id: ConversationId,
        new_channel_id: ConversationId,
        channel_elapsed_seconds: i64,
        permission_muted: bool,
    },
    VoiceDisconnected {
        user_id: UserId,
        channel_id: ConversationId,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(
            feature = "typescript",
            ts(optional, type = "'displaced' | 'rejected'")
        )]
        reason: Option<VoiceEnd>,
    },
    DmCallIncoming {
        dm_channel_id: ConversationId,
        caller_id: UserId,
        caller_name: String,
    },
    DmCallAccepted {
        dm_channel_id: ConversationId,
        answered_by_user_id: UserId,
    },
    DmCallRejected {
        dm_channel_id: ConversationId,
    },
    DmCallWaiting {
        dm_channel_id: ConversationId,
        ends_at: Option<i64>,
    },
    DmCallEnded {
        dm_channel_id: ConversationId,
    },

    SoundboardUpdated {
        space_id: SpaceId,
    },
    SoundboardPlay {
        channel_id: ConversationId,
        space_id: SpaceId,
        #[cfg_attr(feature = "typescript", ts(type = "SoundboardSound"))]
        sound: Sound,
    },
    GameUpdated {
        channel_id: ConversationId,
        game_id: String,
        room_id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "typescript", ts(optional))]
        room_list_changed: Option<bool>,
    },
    SpaceGamesUpdated {
        space_id: SpaceId,
    },
    InteractionCreated {
        #[cfg_attr(feature = "typescript", ts(type = "BotInteraction"))]
        interaction: Value,
    },
    InteractionEphemeral {
        #[cfg_attr(feature = "typescript", ts(type = "EphemeralReply"))]
        reply: Box<EphemeralReply>,
    },
}

/// A refusal over the WebSocket. Like the HTTP one, with the words this side uses.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
#[expect(missing_docs, reason = "the names say it")]
pub struct Refused {
    pub message: String,
    pub code: crate::ErrorCode,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "typescript", ts(optional, type = "ErrorDetails"))]
    pub details: Option<BTreeMap<String, Value>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "typescript", ts(optional))]
    pub retry_after: Option<u64>,
    /// The call that was refused.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "typescript", ts(optional))]
    pub dm_channel_id: Option<ConversationId>,
}

impl From<ErrorBody> for Refused {
    fn from(body: ErrorBody) -> Self {
        Self {
            message: body.error,
            code: body.code,
            details: body.details,
            retry_after: body.retry_after,
            dm_channel_id: None,
        }
    }
}

/// Who is in which call.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct VoiceSnapshot {
    /// The people in each channel.
    pub voice_states: BTreeMap<ConversationId, Vec<UserId>>,
    /// How long each call has been going on.
    pub voice_channel_elapsed_seconds: BTreeMap<ConversationId, i64>,
    /// What each of them has switched on.
    pub voice_user_states: BTreeMap<UserId, VoiceStatus>,
    /// What is imposed on them. Keyed `space:user`.
    pub space_voice_states: BTreeMap<String, VoiceRestriction>,
}

/// Everything a new session starts from.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
#[expect(missing_docs, reason = "specified in docs/systems/websocket.md")]
pub struct Ready {
    /// What to say to resume it. Only for a resumable session.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "typescript", ts(optional))]
    pub session: Option<String>,
    pub user: User,
    pub spaces: Vec<FullSpace>,
    pub dm_channels: Vec<DmChannel>,
    pub folders: Vec<SpaceFolder>,
    #[cfg_attr(feature = "typescript", ts(type = "SpaceLayoutItem[] | null"))]
    pub space_layout: Option<SpaceLayout>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "typescript", ts(optional))]
    pub layout_updated_at: Option<i64>,
    pub sidebar_dms: Vec<ConversationId>,
    pub read_states: Vec<ReadState>,
    pub unread_counts: BTreeMap<ConversationId, u32>,
    pub unread_mention_counts: BTreeMap<ConversationId, u32>,
    #[serde(flatten)]
    pub voice: VoiceSnapshot,
    pub active_calls: Vec<ActiveCall>,
    pub user_activities: BTreeMap<UserId, Vec<Activity>>,
    pub supports_poke: bool,
    pub supports_games: bool,
    pub supports_send_keys: bool,
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_client_event_is_read_by_its_type() {
        let event = serde_json::from_value(json!({
            "type": "message_create", "channelId": "5", "content": "hi", "somethingNew": 1,
        }));

        assert!(matches!(
            event.unwrap(),
            ClientEvent::MessageCreate { channel_id, content, reply_to_id: None }
                if channel_id == ConversationId::new(5) && content == "hi"
        ));
    }

    #[test]
    fn an_event_without_fields_may_carry_some() {
        let event = serde_json::from_value(json!({ "type": "voice_leave", "channelId": "5" }));

        assert!(matches!(event.unwrap(), ClientEvent::VoiceLeave {}));
    }

    #[test]
    fn a_server_event_names_its_type_and_its_fields_as_the_client_reads_them() {
        let event = ServerEvent::MessageDeleted {
            message_id: MessageId::new(1),
            channel_id: ConversationId::new(9_007_199_254_740_993),
        };

        assert_eq!(
            serde_json::to_value(event).unwrap(),
            json!({ "type": "message_deleted", "messageId": "1", "channelId": "9007199254740993" }),
        );
    }
    /// What `websocket.md` promises: a newer server can say more than a client knows.
    #[test]
    fn a_client_reads_an_event_with_fields_it_does_not_know() {
        let event = serde_json::from_value(json!({
            "type": "voice_disconnected", "userId": "1", "channelId": "2", "somethingNew": {},
        }));

        assert!(matches!(
            event.unwrap(),
            ServerEvent::VoiceDisconnected { reason: None, .. }
        ));
    }

    #[test]
    fn a_reply_to_a_deleted_message_is_not_the_same_as_no_reply() {
        let message = |reply_to: Value| {
            let mut message = json!({
                "id": "3", "channelId": "2", "userId": "webhook:7", "replyToId": "1",
                "content": "hi", "type": "user", "editedAt": null, "createdAt": 5,
                "user": {
                    "id": "webhook:7", "username": "news", "displayName": null, "avatar": null,
                    "banner": null, "accentColor": null, "avatarColor": null, "bio": null,
                    "status": "offline", "customStatus": null, "isAdmin": false, "isBot": true,
                    "discoverable": false, "profileUpdatedAt": 0, "createdAt": 0,
                },
                "attachments": [], "embeds": [], "reactions": [],
            });
            message
                .as_object_mut()
                .unwrap()
                .extend(reply_to.as_object().unwrap().clone());
            serde_json::from_value::<Message>(message).unwrap()
        };

        assert_eq!(message(json!({})).reply_to, None);
        assert_eq!(message(json!({ "replyTo": null })).reply_to, Some(None));
        assert!(matches!(message(json!({})).user, crate::Author::Webhook(_)));
    }
}
