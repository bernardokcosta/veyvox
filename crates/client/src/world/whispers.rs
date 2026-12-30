//! Answers of bots that only this account sees.
//!
//! The server does not keep them. They are here until somebody dismisses them or signs out.

use std::collections::{HashMap, VecDeque};

use veyvox_domain::ids::ConversationId;
use veyvox_protocol::commands::{EphemeralReply, Place};

use super::World;

/// How many are kept for one conversation. The oldest go first.
const LIMIT: usize = 100;

/// The answers of each conversation, the oldest first.
#[derive(Debug, Clone, Default)]
pub(super) struct Whispers(HashMap<ConversationId, VecDeque<EphemeralReply>>);

impl Whispers {
    fn arrived(&mut self, reply: EphemeralReply) {
        let replies = self.0.entry(place_of(&reply)).or_default();
        if replies.iter().any(|it| it.id == reply.id) {
            return;
        }

        let index = replies.partition_point(|it| it.created_at <= reply.created_at);
        replies.insert(index, reply);
        if replies.len() > LIMIT {
            replies.pop_front();
        }
    }

    pub(super) fn forget(&mut self, id: ConversationId) {
        self.0.remove(&id);
    }
}

impl World {
    /// What bots answered only to this account in a conversation, the oldest first.
    pub fn whispers(&self, id: ConversationId) -> impl Iterator<Item = &EphemeralReply> {
        self.whispers.0.get(&id).into_iter().flatten()
    }

    /// Takes one of them away.
    pub fn dismiss_whisper(&mut self, id: ConversationId, reply_id: &str) {
        if let Some(replies) = self.whispers.0.get_mut(&id) {
            replies.retain(|it| it.id != reply_id);
        }
    }

    pub(super) fn whispered(&mut self, reply: EphemeralReply) {
        // Where the conversation is not seen, nobody would ever dismiss it.
        if self.kind(place_of(&reply)).is_some() {
            self.meet(reply.user.clone());
            self.whispers.arrived(reply);
        }
    }
}

const fn place_of(reply: &EphemeralReply) -> ConversationId {
    match reply.place {
        Place::Channel { channel_id, .. } => channel_id,
        Place::Dm { dm_channel_id } => dm_channel_id,
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use veyvox_domain::ids::ConversationId;

    use super::LIMIT;
    use crate::world::{
        World,
        fixtures::{GENERAL, TALK, hear, user, with, world},
    };

    fn whisper(world: &mut World, id: &str, at: i64, place: &serde_json::Value) {
        let mut reply = json!({
            "id": id, "interactionId": "i", "command": "ping", "content": id, "createdAt": at,
            "user": with(user(77), json!({ "isBot": true })),
        });
        let fields = place.as_object().unwrap().clone();
        reply.as_object_mut().unwrap().extend(fields);
        hear(
            world,
            json!({ "type": "interaction_ephemeral", "reply": reply }),
        );
    }

    fn ids(world: &World, id: ConversationId) -> Vec<&str> {
        world.whispers(id).map(|it| it.id.as_str()).collect()
    }

    fn general() -> serde_json::Value {
        json!({ "channelId": GENERAL, "spaceId": "10" })
    }

    #[test]
    fn whispers_are_kept_by_conversation_from_the_oldest() {
        let mut world = world();
        whisper(&mut world, "late", 30, &general());
        whisper(&mut world, "early", 10, &general());
        whisper(&mut world, "direct", 20, &json!({ "dmChannelId": TALK }));
        assert_eq!(ids(&world, GENERAL), ["early", "late"]);
        assert_eq!(ids(&world, TALK), ["direct"]);
    }

    #[test]
    fn a_whisper_that_comes_twice_is_there_once() {
        let mut world = world();
        whisper(&mut world, "one", 10, &general());
        whisper(&mut world, "one", 10, &general());
        assert_eq!(ids(&world, GENERAL), ["one"]);
    }

    #[test]
    fn a_dismissed_whisper_is_gone_and_the_others_stay() {
        let mut world = world();
        whisper(&mut world, "one", 10, &general());
        whisper(&mut world, "two", 20, &general());
        world.dismiss_whisper(GENERAL, "one");
        world.dismiss_whisper(TALK, "two");
        assert_eq!(ids(&world, GENERAL), ["two"]);
    }

    #[test]
    fn the_oldest_whispers_go_when_there_are_too_many() {
        let mut world = world();
        for at in 0..=LIMIT {
            whisper(
                &mut world,
                &at.to_string(),
                at.try_into().unwrap(),
                &general(),
            );
        }
        let ids = ids(&world, GENERAL);
        assert_eq!((ids.len(), ids[0]), (LIMIT, "1"));
    }

    #[test]
    fn a_whisper_in_a_conversation_that_is_not_seen_is_left_out() {
        let mut world = world();
        whisper(
            &mut world,
            "one",
            10,
            &json!({ "channelId": "999", "spaceId": "10" }),
        );
        assert_eq!(ids(&world, ConversationId::new(999)), Vec::<&str>::new());
    }

    #[test]
    fn whispers_stay_over_a_new_connection_but_not_for_another_account() {
        let mut before = world();
        whisper(&mut before, "one", 10, &general());
        let mut after = world();
        after.follow(before.clone());
        assert_eq!(ids(&after, GENERAL), ["one"]);
    }
}
