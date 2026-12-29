//! What is worth to be told about when it happens, and how much waits.
//!
//! The rule is the one of `packages/shared/src/messageAlerts.ts`, which the web client and
//! the notifications of the server follow. Whether somebody sees it happen anyway is up to
//! whoever shows things.

use std::collections::BTreeSet;

use veyvox_domain::ids::{ConversationId, SpaceId};
use veyvox_protocol::{
    AuthorId, FriendRequest, Message, NotificationLevel, NotificationSetting, RequestStatus, Status,
};

use super::{World, calls::Ring, is_passive};

/// Whether a setting says to be told nothing at that time.
#[must_use]
pub fn is_muted(setting: &NotificationSetting, now_ms: i64) -> bool {
    setting.muted && setting.muted_until.is_none_or(|until| until > now_ms)
}

/// Whether somebody who looks at the channel shall see a poke happen: as somebody who wants to
/// be told about something there. Their own they always see.
#[must_use]
pub fn shows_poke(world: &World, poke: &Message, now_ms: i64) -> bool {
    if poke.user_id == AuthorId::Account(world.me().id) {
        return true;
    }
    let id = poke.place.channel_id;
    let Some((space, _)) = world.channel(id) else {
        return false;
    };
    !world.is_not_to_be_disturbed()
        && !world.is_channel_muted(space.id(), id, now_ms)
        && world.level(space.id(), id) != NotificationLevel::Nothing
}

impl World {
    /// Whether a channel is silent at that time, by itself or with its space.
    #[must_use]
    pub fn is_channel_muted(&self, space: SpaceId, channel: ConversationId, now_ms: i64) -> bool {
        [Some(channel), None].into_iter().any(|channel| {
            let setting = self.notification_setting(space, channel);
            setting.is_some_and(|setting| is_muted(setting, now_ms))
        })
    }

    /// Whether a message is worth to be told about. `every_message` is for a sound with
    /// every message, which somebody can choose; it counts where nothing else was chosen
    /// than to be told of mentions.
    #[must_use]
    pub fn alerts(&self, message: &Message, every_message: bool, now_ms: i64) -> bool {
        if message.user_id == AuthorId::Account(self.me().id) || is_passive(message) {
            return false;
        }
        if message.place.dm_channel_id.is_some() {
            return true;
        }
        let id = message.place.channel_id;
        let Some((space, _)) = self.channel(id) else {
            return false;
        };
        if self.is_channel_muted(space.id(), id, now_ms) {
            return false;
        }
        match self.level(space.id(), id) {
            NotificationLevel::All => true,
            NotificationLevel::Mentions => every_message || self.is_meant(message),
            NotificationLevel::Nothing => false,
        }
    }

    /// What one wants to be told about in a channel.
    fn level(&self, space: SpaceId, channel: ConversationId) -> NotificationLevel {
        let level = |channel| self.notification_setting(space, channel)?.level;
        level(Some(channel))
            .or_else(|| level(None))
            .unwrap_or_default()
    }

    /// Whether one does not want to be disturbed by anything.
    #[must_use]
    pub fn is_not_to_be_disturbed(&self) -> bool {
        self.me().status == Status::Dnd
    }

    /// The call that rings aloud. It goes on until somebody answers or gives up.
    #[must_use]
    pub fn rings(&self) -> Option<&Ring> {
        self.calls
            .ringing()
            .filter(|_| !self.is_not_to_be_disturbed())
    }

    /// Those who ask to be friends and have no answer yet.
    pub fn askers(&self) -> impl Iterator<Item = &FriendRequest> {
        let me = self.me().id;
        self.requests()
            .filter(move |it| it.to_id == me && it.status == RequestStatus::Pending)
    }

    /// Every channel and direct conversation with something to read.
    #[must_use]
    pub fn unread_conversations(&self) -> BTreeSet<ConversationId> {
        self.unread.conversations().collect()
    }

    /// How much waits: direct messages, mentions, and people who ask to be friends.
    #[must_use]
    pub fn waiting(&self) -> u32 {
        let messages = self
            .conversations
            .keys()
            .filter(|id| self.unread.is_unread(**id))
            // There is at least one before anybody counted.
            .map(|id| self.unread.messages(*id).unwrap_or(1));
        let mentions = self.spaces().map(|space| self.space_mentions(space));
        let askers = u32::try_from(self.askers().count()).unwrap_or(u32::MAX);
        messages.chain(mentions).chain([askers]).sum()
    }
}

#[cfg(test)]
mod tests {
    use rstest::rstest;
    use serde_json::{Value, json};
    use veyvox_protocol::ServerEvent;

    use super::{
        super::tests::{GENERAL, NOW, TALK, hear, message, world},
        *,
    };

    fn setting(channel: Option<ConversationId>, fields: &Value) -> NotificationSetting {
        let mut setting = json!({
            "spaceId": "10", "channelId": channel, "level": null, "muted": false,
            "mutedUntil": null, "updatedAt": 0,
        });
        let own = setting.as_object_mut().unwrap();
        own.extend(fields.as_object().unwrap().clone());
        serde_json::from_value(setting).unwrap()
    }

    fn written(place: ConversationId, from: u64, fields: Value) -> Message {
        let direct = (place == TALK).then_some(TALK);
        let mut message = message(200, place, from, fields);
        message["dmChannelId"] = json!(direct);
        serde_json::from_value(message).unwrap()
    }

    #[rstest]
    #[case::all("all", false, "hi", false, true)]
    #[case::mentions("mentions", false, "hi", false, false)]
    #[case::a_mention("mentions", false, "hi <@1>", false, true)]
    #[case::a_mention_in_code("mentions", false, "`<@1>`", false, false)]
    #[case::somebody_else("mentions", false, "<@2>", false, false)]
    #[case::every_message("mentions", false, "hi", true, true)]
    #[case::nothing("nothing", false, "<@1>", true, false)]
    #[case::muted("all", true, "<@1>", true, false)]
    fn a_channel_alerts_as_it_was_chosen(
        #[case] level: &str,
        #[case] muted: bool,
        #[case] content: &str,
        #[case] every_message: bool,
        #[case] expected: bool,
    ) {
        let message = written(GENERAL, 2, json!({ "content": content }));
        let chosen = json!({ "level": level, "muted": muted });
        for channel in [Some(GENERAL), None] {
            let mut world = world();
            world.notification_settings_loaded(vec![setting(channel, &chosen)]);

            assert_eq!(world.alerts(&message, every_message, NOW), expected);
        }
    }

    #[test]
    fn a_channel_counts_more_than_its_space_but_not_if_the_space_is_muted() {
        let message = written(GENERAL, 2, json!({}));
        let all = setting(Some(GENERAL), &json!({ "level": "all" }));
        let mut world = world();
        assert!(!world.alerts(&message, false, NOW));

        let nothing = setting(None, &json!({ "level": "nothing" }));
        world.notification_settings_loaded(vec![all.clone(), nothing]);
        assert!(world.alerts(&message, false, NOW));

        let muted = setting(None, &json!({ "muted": true, "mutedUntil": NOW + 1 }));
        world.notification_settings_loaded(vec![all, muted]);
        assert!(!world.alerts(&message, false, NOW));
        assert!(world.alerts(&message, false, NOW + 1));
    }

    #[rstest]
    #[case::usually(2, &json!({}), true)]
    #[case::only_mentions(2, &json!({ "level": "mentions" }), true)]
    #[case::nothing(2, &json!({ "level": "nothing" }), false)]
    #[case::muted(2, &json!({ "muted": true }), false)]
    #[case::ones_own(1, &json!({ "level": "nothing", "muted": true }), true)]
    fn a_poke_is_seen_where_somebody_wants_to_be_told_of_things(
        #[case] from: u64,
        #[case] chosen: &Value,
        #[case] expected: bool,
    ) {
        let poke = written(GENERAL, from, json!({ "type": "system" }));
        let mut world = world();
        world.notification_settings_loaded(vec![setting(Some(GENERAL), chosen)]);

        assert_eq!(shows_poke(&world, &poke, NOW), expected);
        assert!(!world.alerts(&poke, true, NOW));
    }

    #[test]
    fn a_direct_message_always_alerts_unless_it_is_ones_own() {
        let world = world();

        assert!(world.alerts(&written(TALK, 2, json!({ "content": null })), false, NOW));
        assert!(!world.alerts(&written(TALK, 1, json!({})), true, NOW));
    }

    #[rstest]
    #[case(GENERAL, r#"{"event":"channel_poke"}"#)]
    #[case(
        TALK,
        r#"{"event":"message_pinned","messageId":"1","pinnedMessageAuthorId":"2"}"#
    )]
    fn what_the_server_only_notes_alerts_nobody(
        #[case] place: ConversationId,
        #[case] content: &str,
    ) {
        let note = json!({ "type": "system", "content": content });
        let mut world = world();
        world.notification_settings_loaded(vec![setting(None, &json!({ "level": "all" }))]);

        assert!(!world.alerts(&written(place, 2, note), true, NOW));
    }

    #[test]
    fn direct_messages_mentions_and_requests_wait_and_not_everything_unread() {
        let mut world = world();
        // One message waits in a channel already, and mentions nobody.
        assert_eq!(world.waiting(), 0);

        for (id, place, content) in [
            (201, GENERAL, "<@1>"),
            (202, GENERAL, "x"),
            (203, TALK, "x"),
        ] {
            let mut message = written(place, 2, json!({ "content": content }));
            message.id = veyvox_domain::ids::MessageId::new(id);
            world.apply(if place == TALK {
                ServerEvent::DmMessageCreated { message }
            } else {
                ServerEvent::MessageCreated { message }
            });
        }
        assert_eq!(world.waiting(), 2);

        let request = |id: &str, from: &str, to: &str| {
            json!({
                "id": id, "fromId": from, "toId": to, "status": "pending", "createdAt": 0,
                "user": null,
            })
        };
        let requests = json!([request("1", "2", "1"), request("2", "1", "3")]);
        world.requests_loaded(serde_json::from_value(requests).unwrap());
        assert_eq!(world.waiting(), 3);
    }

    #[test]
    fn a_call_rings_unless_one_is_not_to_be_disturbed() {
        let mut world = world();
        let call = json!({
            "type": "dm_call_incoming", "dmChannelId": TALK, "callerId": "2", "callerName": "Bob",
        });
        hear(&mut world, call);
        assert!(world.rings().is_some());

        let status = json!({ "type": "presence_update", "userId": "1", "status": "dnd" });
        hear(&mut world, status);
        assert!(world.rings().is_none());
    }
}
