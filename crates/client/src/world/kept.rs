//! Messages that are kept: what is pinned in a conversation, and which messages one
//! bookmarked there. Both are asked for when somebody looks at the conversation.

use std::collections::{BTreeSet, HashMap};

use veyvox_domain::ids::{ConversationId, MessageId, UserId};
use veyvox_protocol::{Bookmark, Message, PinnedMessage, Pins, ServerEvent};

use super::{Need, World};

/// Something the server was asked for. Only the answer to the last question counts: one
/// before it can be older than what happened since.
#[derive(Debug, Clone, Default)]
struct Answered<T> {
    value: Option<T>,
    turn: u32,
    is_asked: bool,
}

impl<T> Answered<T> {
    /// Asks, and returns the number of the question.
    const fn ask(&mut self) -> u32 {
        self.turn += 1;
        self.is_asked = true;
        self.turn
    }

    /// Asks if nobody did.
    fn want(&mut self) -> Option<u32> {
        (self.value.is_none() && !self.is_asked).then(|| self.ask())
    }

    fn answer(&mut self, turn: u32, value: Option<T>) {
        if turn == self.turn {
            self.is_asked = false;
            if value.is_some() {
                self.value = value;
            }
        }
    }
}

/// What is kept of the conversations that were looked at.
#[derive(Debug, Clone, Default)]
pub(super) struct Kept {
    pins: HashMap<ConversationId, Answered<Pins>>,
    bookmarks: HashMap<ConversationId, Answered<BTreeSet<MessageId>>>,
}

impl Kept {
    pub(super) fn forget(&mut self, id: ConversationId) {
        self.pins.remove(&id);
        self.bookmarks.remove(&id);
    }

    /// Whether anybody wanted to know what is kept of it.
    pub(super) fn was_looked_at(&self, id: ConversationId) -> bool {
        self.pins.contains_key(&id)
    }

    /// The text of a message is different.
    pub(super) fn edited(&mut self, message: &Message) {
        let board = self.pins.get_mut(&message.place.channel_id);
        let pins = board.and_then(|board| board.value.as_mut());
        for pinned in pins.into_iter().flat_map(|pins| &mut pins.pins) {
            if pinned.pin.message_id == message.id {
                pinned.message = message.clone();
            }
        }
    }

    pub(super) fn deleted(&mut self, id: ConversationId, message: MessageId) {
        let board = self.pins.get_mut(&id);
        if let Some(pins) = board.and_then(|board| board.value.as_mut()) {
            pins.pins.retain(|pinned| pinned.pin.message_id != message);
        }
    }
}

impl World {
    /// Looks at what is kept of a conversation, which is asked for if it is not there.
    pub fn look_at_kept(&mut self, id: ConversationId) -> Vec<Need> {
        let Some(kind) = self.kind(id) else {
            return Vec::new();
        };
        let pins = self.kept.pins.entry(id).or_default().want();
        let bookmarks = self.kept.bookmarks.entry(id).or_default().want();
        let pins = pins.map(|turn| Need::Pins { kind, id, turn });
        let bookmarks = bookmarks.map(|turn| Need::Bookmarked { kind, id, turn });
        pins.into_iter().chain(bookmarks).collect()
    }

    /// What [`Need::Pins`] asked for, or `None` if it cannot be had.
    pub fn pins_loaded(&mut self, id: ConversationId, turn: u32, pins: Option<Pins>) {
        if let Some(board) = self.kept.pins.get_mut(&id) {
            board.answer(turn, pins);
        }
    }

    /// What [`Need::Bookmarked`] asked for, or `None` if it cannot be had.
    pub fn bookmarked_loaded(
        &mut self,
        id: ConversationId,
        turn: u32,
        messages: Option<Vec<MessageId>>,
    ) {
        if let Some(bookmarks) = self.kept.bookmarks.get_mut(&id) {
            bookmarks.answer(turn, messages.map(BTreeSet::from_iter));
        }
    }

    /// The pinned messages of a conversation, oldest pin first. Empty until they arrive.
    #[must_use]
    pub fn pins(&self, id: ConversationId) -> &[PinnedMessage] {
        self.board(id).map_or(&[], |pins| &pins.pins)
    }

    /// Whether a message is pinned.
    #[must_use]
    pub fn is_pinned(&self, id: ConversationId, message: MessageId) -> bool {
        let mut pins = self.pins(id).iter();
        pins.any(|pinned| pinned.pin.message_id == message)
    }

    /// Until when somebody else's pins were not seen yet: say so with
    /// [`World::see_pins`] when they are on the screen.
    #[must_use]
    pub fn unseen_pins(&self, id: ConversationId) -> Option<i64> {
        let board = self.board(id)?;
        let seen_at = board.seen_at.unwrap_or_default();
        let is_new = |pinned: &&PinnedMessage| {
            pinned.pin.created_at > seen_at && pinned.pin.pinned_by_id != Some(self.me.id)
        };
        board
            .pins
            .iter()
            .any(|pinned| is_new(&pinned))
            .then(|| board.pins.iter().map(|it| it.pin.created_at).max())
            .flatten()
    }

    /// The pins up to this time were seen. The server has to be told.
    pub fn see_pins(&mut self, id: ConversationId, seen_at: i64) {
        let board = self.kept.pins.get_mut(&id);
        if let Some(pins) = board.and_then(|board| board.value.as_mut()) {
            pins.seen_at = pins.seen_at.max(Some(seen_at));
        }
    }

    /// Whether one bookmarked a message. `false` until that is known.
    #[must_use]
    pub fn is_bookmarked(&self, id: ConversationId, message: MessageId) -> bool {
        let bookmarks = self.kept.bookmarks.get(&id);
        bookmarks.is_some_and(|it| it.value.iter().any(|ids| ids.contains(&message)))
    }

    fn board(&self, id: ConversationId) -> Option<&Pins> {
        self.kept.pins.get(&id)?.value.as_ref()
    }

    /// Gives the event back if it is not about something kept.
    pub(super) fn apply_to_kept(
        &mut self,
        event: ServerEvent,
    ) -> Result<Vec<Need>, Box<ServerEvent>> {
        match event {
            ServerEvent::MessagePinned {
                channel_id,
                system_message,
                ..
            } => {
                let mut needs = self.pins_changed(channel_id);
                needs.extend(self.arrived(system_message));
                return Ok(needs);
            }
            ServerEvent::MessageUnpinned {
                channel_id,
                message_id,
            } => {
                self.kept.deleted(channel_id, message_id);
                let is_asked = self
                    .kept
                    .pins
                    .get(&channel_id)
                    .is_some_and(|it| it.is_asked);
                if is_asked {
                    return Ok(self.pins_changed(channel_id));
                }
            }
            ServerEvent::PinsAck {
                channel_id,
                seen_at,
            } => self.see_pins(channel_id, seen_at),
            ServerEvent::BookmarkAdded { bookmark } => {
                let Bookmark {
                    channel_id,
                    message_id,
                    ..
                } = *bookmark;
                return Ok(self.bookmark(channel_id, message_id, true));
            }
            ServerEvent::BookmarkRemoved {
                channel_id,
                message_id,
                ..
            } => return Ok(self.bookmark(channel_id, message_id, false)),
            event => return Err(Box::new(event)),
        }
        Ok(Vec::new())
    }

    /// Asks for the pins again, if anybody looked at them.
    fn pins_changed(&mut self, id: ConversationId) -> Vec<Need> {
        let Some(kind) = self.kind(id) else {
            return Vec::new();
        };
        let board = self.kept.pins.get_mut(&id);
        board.map_or_default(|board| {
            let turn = board.ask();
            vec![Need::Pins { kind, id, turn }]
        })
    }

    fn bookmark(&mut self, id: ConversationId, message: MessageId, is_there: bool) -> Vec<Need> {
        let Some(kind) = self.kind(id) else {
            return Vec::new();
        };
        let Some(bookmarks) = self.kept.bookmarks.get_mut(&id) else {
            return Vec::new();
        };
        if let Some(messages) = &mut bookmarks.value {
            if is_there {
                messages.insert(message);
            } else {
                messages.remove(&message);
            }
        }
        if !bookmarks.is_asked {
            return Vec::new();
        }
        let turn = bookmarks.ask();
        vec![Need::Bookmarked { kind, id, turn }]
    }
}

/// Whose pins somebody may take away: with `can_manage` everybody's, else only the own.
#[must_use]
pub fn can_unpin(pinned: &PinnedMessage, me: UserId, can_manage: bool) -> bool {
    can_manage || pinned.pin.pinned_by_id == Some(me)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::{
        api::Kind,
        world::tests::{GENERAL, hear, message, world},
    };

    const ME: u64 = 1;
    const BOB: u64 = 2;

    fn pins(pins: &[(u64, u64, i64)], seen_at: Option<i64>) -> Pins {
        let pins: Vec<_> = pins
            .iter()
            .map(|(id, by, at)| {
                json!({
                    "id": id.to_string(),
                    "channelId": GENERAL.to_string(),
                    "messageId": id.to_string(),
                    "pinnedById": by.to_string(),
                    "createdAt": at,
                    "message": message(*id, GENERAL, BOB, json!({})),
                })
            })
            .collect();
        serde_json::from_value(json!({ "pins": pins, "seenAt": seen_at })).unwrap()
    }

    fn id(id: u64) -> MessageId {
        MessageId::new(id)
    }

    /// A world where the channel was looked at and has these.
    fn looked_at(board: Pins, bookmarks: &[u64]) -> World {
        let mut world = world();
        let needs = world.look_at_kept(GENERAL);
        assert_eq!(
            needs,
            [
                Need::Pins {
                    kind: Kind::Channel,
                    id: GENERAL,
                    turn: 1
                },
                Need::Bookmarked {
                    kind: Kind::Channel,
                    id: GENERAL,
                    turn: 1
                },
            ]
        );
        world.pins_loaded(GENERAL, 1, Some(board));
        let bookmarks = bookmarks.iter().copied().map(id).collect();
        world.bookmarked_loaded(GENERAL, 1, Some(bookmarks));
        world
    }

    fn pinned_event() -> serde_json::Value {
        json!({
            "type": "message_pinned", "channelId": GENERAL.to_string(), "messageId": "8",
            "pinnedById": "2", "createdAt": 20,
            "systemMessage": message(900, GENERAL, BOB, json!({})),
        })
    }

    #[test]
    fn what_is_kept_is_asked_for_once() {
        let mut world = looked_at(pins(&[(5, BOB, 10)], None), &[7]);

        assert_eq!(world.look_at_kept(GENERAL), []);
        assert!(world.is_pinned(GENERAL, id(5)));
        assert!(world.is_bookmarked(GENERAL, id(7)));
        assert!(!world.is_bookmarked(GENERAL, id(5)));
    }

    #[test]
    fn what_could_not_be_had_can_be_asked_for_again() {
        let mut world = world();
        world.look_at_kept(GENERAL);
        world.pins_loaded(GENERAL, 1, None);
        world.bookmarked_loaded(GENERAL, 1, None);

        assert_eq!(world.look_at_kept(GENERAL).len(), 2);
    }

    #[test]
    fn a_new_pin_is_asked_for_and_an_older_answer_is_not_taken() {
        let mut world = looked_at(pins(&[], None), &[]);
        let first = hear(&mut world, pinned_event());
        let second = hear(&mut world, pinned_event());
        assert_eq!(
            first,
            [Need::Pins {
                kind: Kind::Channel,
                id: GENERAL,
                turn: 2
            }]
        );
        assert_eq!(
            second,
            [Need::Pins {
                kind: Kind::Channel,
                id: GENERAL,
                turn: 3
            }]
        );

        world.pins_loaded(GENERAL, 3, Some(pins(&[(8, BOB, 20)], None)));
        world.pins_loaded(GENERAL, 2, Some(pins(&[], None)));

        assert!(world.is_pinned(GENERAL, id(8)));
    }

    #[test]
    fn a_pin_somebody_else_made_is_unseen_until_it_was_seen() {
        let mut world = looked_at(pins(&[(5, BOB, 10), (6, ME, 30)], Some(5)), &[]);
        assert_eq!(world.unseen_pins(GENERAL), Some(30));

        world.see_pins(GENERAL, 30);
        assert_eq!(world.unseen_pins(GENERAL), None);

        let own = looked_at(pins(&[(6, ME, 30)], None), &[]);
        assert_eq!(own.unseen_pins(GENERAL), None);
    }

    #[test]
    fn a_message_that_goes_is_not_pinned_any_more() {
        let mut world = looked_at(pins(&[(5, BOB, 10), (6, BOB, 11)], None), &[]);
        let place = GENERAL.to_string();
        hear(
            &mut world,
            json!({ "type": "message_unpinned", "channelId": place, "messageId": "5" }),
        );
        hear(
            &mut world,
            json!({ "type": "message_deleted", "channelId": place, "messageId": "6" }),
        );

        assert_eq!(world.pins(GENERAL), []);
    }

    #[test]
    fn a_bookmark_changes_with_every_session_of_the_account() {
        let mut world = looked_at(pins(&[], None), &[7]);
        let gone = json!({
            "type": "bookmark_removed", "kind": "channel",
            "channelId": GENERAL.to_string(), "messageId": "7",
        });
        assert_eq!(hear(&mut world, gone), []);
        assert!(!world.is_bookmarked(GENERAL, id(7)));

        let new = json!({ "type": "bookmark_added", "bookmark": {
            "id": "1", "kind": "channel", "messageId": "9", "channelId": GENERAL.to_string(),
            "spaceId": null, "content": "x", "authorId": "2", "authorName": "bob",
            "spaceName": null, "channelName": null, "messageCreatedAt": 1, "createdAt": 2,
            "attachments": [], "status": "ok",
        }});
        assert_eq!(hear(&mut world, new), []);
        assert!(world.is_bookmarked(GENERAL, id(9)));
    }

    #[test]
    fn who_may_not_manage_takes_away_only_own_pins() {
        let board = pins(&[(5, BOB, 10), (6, ME, 11)], None);
        let me = UserId::new(ME);
        let can: Vec<_> = board
            .pins
            .iter()
            .map(|pin| can_unpin(pin, me, false))
            .collect();

        assert_eq!(can, [false, true]);
        assert!(can_unpin(&board.pins[0], me, true));
    }
}
