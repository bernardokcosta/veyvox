//! Somebody is poked: their picture shakes for whoever has the channel open.

use std::time::Duration;

use dioxus::{core::Task, prelude::*};
use veyvox_client::{
    time::sleep,
    world::{World, alerts::shows_poke},
};
use veyvox_domain::ids::{ConversationId, MessageId, UserId};
use veyvox_protocol::{AuthorId, Message, MessageKind, ServerEvent, SystemEvent};

use super::lines::Line;

/// As long as the longer one of the two animations of `styles/motion.css`.
const LASTS: Duration = Duration::from_millis(650);

/// Somebody was poked just now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Poke {
    /// Where.
    place: ConversationId,
    target: UserId,
    /// The line that tells of it.
    told: MessageId,
}

impl Poke {
    /// The poke that an event tells of, if it is one that is shown.
    pub(crate) fn of(event: &ServerEvent, world: &World, now_ms: i64) -> Option<Self> {
        let ServerEvent::ChannelPoke { message } = event else {
            return None;
        };
        if message.kind != MessageKind::System || !shows_poke(world, message, now_ms) {
            return None;
        }
        let content = message.content.as_deref()?;
        let Ok(SystemEvent::ChannelPoke { target_user_id, .. }) = serde_json::from_str(content)
        else {
            return None;
        };
        Some(Self {
            place: message.place.channel_id,
            target: target_user_id,
            told: message.id,
        })
    }

    /// The newest message that shows the picture of whoever was poked.
    fn shows_at(&self, lines: &[Line]) -> Option<MessageId> {
        lines.iter().rev().find_map(|line| match line {
            Line::Message { message, has_head } => {
                (shows_picture(message, *has_head) && self.is_by(message)).then_some(message.id)
            }
            _ => None,
        })
    }

    fn is_by(&self, message: &Message) -> bool {
        message.kind == MessageKind::User && message.user_id == AuthorId::Account(self.target)
    }
}

/// Whether the picture of its author stands beside a message.
pub(super) fn shows_picture(message: &Message, has_head: bool) -> bool {
    has_head || matches!(message.reply_to, Some(Some(_)))
}

/// The last poke, for everything below.
#[derive(Clone, Copy)]
pub(crate) struct Pokes(Signal<Option<Poke>>);

impl Pokes {
    pub(crate) fn new() -> Self {
        Self(Signal::new(None))
    }

    pub(crate) fn show(mut self, poke: Poke) {
        self.0.set(Some(poke));
    }
}

/// A message whose picture shakes, and the poke it is for: another one begins again.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Shaking {
    pub(super) message: MessageId,
    pub(super) poke: MessageId,
}

/// Which message of this conversation shakes. `find` looks at what is in the list.
pub(super) fn use_shaking(
    place: ConversationId,
    find: impl Fn(&dyn Fn(&[Line]) -> Option<MessageId>) -> Option<MessageId> + 'static,
) -> ReadSignal<Option<Shaking>> {
    let mut last = use_context::<Pokes>().0;
    let mut shaking = use_signal(|| None::<Shaking>);
    let mut ending = use_signal(|| None::<Task>);
    use_effect(move || {
        let Some(poke) = last() else {
            return;
        };
        // Whoever comes to the channel later did not see it.
        last.set(None);
        if poke.place != place {
            return;
        }
        let Some(message) = find(&|lines| poke.shows_at(lines)) else {
            return;
        };
        let poke = poke.told;
        shaking.set(Some(Shaking { message, poke }));
        if let Some(task) = ending.take() {
            task.cancel();
        }
        ending.set(Some(spawn(async move {
            sleep(LASTS).await;
            shaking.set(None);
        })));
    });
    shaking.into()
}

#[cfg(test)]
mod tests {
    use rstest::rstest;
    use serde_json::{Value, json};

    use super::*;

    const BOB: u64 = 2;

    fn message(id: u64, from: u64, more: Value) -> Message {
        let mut message = json!({
            "id": id.to_string(), "channelId": "10", "userId": from.to_string(),
            "replyToId": null, "content": "hello", "type": "user", "editedAt": null,
            "createdAt": 0, "attachments": [], "embeds": [], "reactions": [],
            "user": {
                "id": from.to_string(), "username": "bob", "displayName": null, "avatar": null,
                "banner": null, "accentColor": null, "avatarColor": null, "bio": null,
                "status": "online", "customStatus": null, "isAdmin": false, "isBot": false,
                "discoverable": false, "profileUpdatedAt": 0, "createdAt": 0,
            },
        });
        let Value::Object(more) = more else {
            unreachable!("only objects")
        };
        message.as_object_mut().unwrap().extend(more);
        serde_json::from_value(message).unwrap()
    }

    fn line(message: Message, has_head: bool) -> Line {
        Line::Message {
            message: message.into(),
            has_head,
        }
    }

    fn poke() -> Poke {
        Poke {
            place: ConversationId::new(10),
            target: UserId::new(BOB),
            told: MessageId::new(9),
        }
    }

    #[rstest]
    #[case::the_newest(&[(1, BOB, true), (2, BOB, true)], Some(2))]
    #[case::one_with_a_picture(&[(1, BOB, true), (2, BOB, false)], Some(1))]
    #[case::not_somebody_else(&[(1, BOB, true), (2, 3, true)], Some(1))]
    #[case::nobody_there(&[(2, 3, true)], None)]
    fn the_newest_picture_of_whoever_is_poked_shakes(
        #[case] there: &[(u64, u64, bool)],
        #[case] shaking: Option<u64>,
    ) {
        let lines = there
            .iter()
            .map(|(id, from, has_head)| line(message(*id, *from, json!({})), *has_head));
        let lines: Vec<Line> = lines.collect();

        assert_eq!(poke().shows_at(&lines), shaking.map(MessageId::new));
    }

    #[test]
    fn what_the_server_tells_has_no_picture_that_shakes() {
        let told = message(1, BOB, json!({ "type": "system" }));

        assert_eq!(poke().shows_at(&[line(told, true)]), None);
    }
}
