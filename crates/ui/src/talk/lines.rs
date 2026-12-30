//! What stands below what in a conversation.

use veyvox_client::world::{
    history::{History, Shared},
    outbox::Outgoing,
};
use veyvox_domain::ids::{MessageId, UserId};
use veyvox_protocol::{Author, AuthorId, Message, MessageKind, commands::EphemeralReply};

/// Messages of one person that are closer together than this have one head.
const GROUP_MS: i64 = 5 * 60 * 1000;

/// One thing in the list.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Line {
    /// The first message of a day follows.
    Day(i64),
    /// The first message follows that is new for the reader, and maybe the first of a day.
    Unread(Option<i64>),
    Message {
        message: Shared,
        /// Whether it says who wrote it.
        has_head: bool,
    },
    /// A message that is not with the server yet.
    Outgoing { message: Outgoing, has_head: bool },
    /// What a bot said only to the reader.
    Whisper(Box<EphemeralReply>),
}

impl Line {
    /// Stays the same while the list changes around it.
    pub(super) fn key(&self) -> String {
        match self {
            Self::Day(at) => format!("day {at}"),
            Self::Unread(_) => "unread".to_owned(),
            Self::Message { message, .. } => message.id.to_string(),
            Self::Outgoing { message, .. } => message.client_id.clone(),
            Self::Whisper(reply) => format!("whisper {}", reply.id),
        }
    }
}

/// Who wrote something, and when: enough to know what belongs together.
struct Said<'a> {
    author: Option<AuthorId>,
    webhook: Option<&'a Author>,
    at: i64,
}

impl<'a> Said<'a> {
    fn of(message: &'a Message) -> Self {
        let is_person = message.kind == MessageKind::User;
        Self {
            author: is_person.then(|| message.user_id.clone()),
            webhook: message.webhook_id.is_some().then_some(&message.user),
            at: message.created_at,
        }
    }

    /// Whether this goes on where `before` stopped. One webhook can write under several
    /// names.
    fn goes_on(&self, before: &Self) -> bool {
        self.author.is_some()
            && self.author == before.author
            && self.at - before.at < GROUP_MS
            && self
                .webhook
                .is_none_or(|author| before.webhook == Some(author))
    }
}

/// What bots said only to the reader, the oldest first.
pub(super) struct Whispers<Replies> {
    pub(super) replies: Replies,
    /// Whether nothing is missing after the messages. Otherwise what is newer than the last
    /// one belongs further on.
    pub(super) is_present: bool,
}

/// Everything in the list. `unread` is the first message that is new for the reader.
pub(super) fn lines<'a>(
    messages: &'a [Shared],
    outgoing: impl Iterator<Item = &'a Outgoing>,
    whispers: Whispers<impl Iterator<Item = &'a EphemeralReply>>,
    me: UserId,
    unread: Option<MessageId>,
    is_same_day: impl Fn(i64, i64) -> bool,
) -> Vec<Line> {
    let mut lines = Vec::with_capacity(messages.len() + 4);
    let mut before: Option<Said<'a>> = None;
    let mut replies = whispers.replies.peekable();
    // Puts what is above a message, and says whether the message has a head.
    let mut start = |lines: &mut Vec<Line>, said: Said<'a>, is_unread: bool| {
        let mut is_interrupted = false;
        while let Some(reply) = replies.next_if(|it| it.created_at < said.at) {
            lines.push(Line::Whisper(Box::new(reply.clone())));
            is_interrupted = true;
        }

        let last = before.as_ref();
        let is_new_day = last.is_none_or(|last| !is_same_day(last.at, said.at));
        if is_unread {
            lines.push(Line::Unread(is_new_day.then_some(said.at)));
        } else if is_new_day {
            lines.push(Line::Day(said.at));
        }
        let goes_on = !is_interrupted && !is_new_day && last.is_some_and(|last| said.goes_on(last));
        before = Some(said);
        !goes_on
    };

    for message in messages {
        let has_head = start(&mut lines, Said::of(message), unread == Some(message.id));
        lines.push(Line::Message {
            message: message.clone(),
            has_head,
        });
    }
    for message in outgoing {
        let said = Said {
            author: Some(AuthorId::Account(me)),
            webhook: None,
            at: message.created_at,
        };
        let has_head = start(&mut lines, said, false);
        lines.push(Line::Outgoing {
            message: message.clone(),
            has_head,
        });
    }
    if whispers.is_present {
        lines.extend(replies.map(|reply| Line::Whisper(Box::new(reply.clone()))));
    }
    lines
}

/// Whether everything after `read` is loaded.
pub(super) fn reaches(history: &History, read: MessageId) -> bool {
    !history.has_older() || history.messages().first().is_some_and(|it| it.id <= read)
}

/// The first message after `read` that is new for `me`.
pub(super) fn first_unread(history: &History, read: MessageId, me: UserId) -> Option<MessageId> {
    let messages = history.messages().iter();
    let mut new = messages.filter(|it| it.id > read && it.kind == MessageKind::User);
    new.find(|it| it.user_id != AuthorId::Account(me))
        .map(|it| it.id)
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};
    use veyvox_client::api::Kind;
    use veyvox_domain::ids::ConversationId;

    use super::*;

    const DAY_MS: i64 = 24 * 60 * 60 * 1000;
    const ME: UserId = UserId::new(1);

    fn user(id: &str, name: &str) -> Value {
        json!({
            "id": id, "username": name, "displayName": null, "avatar": null, "banner": null,
            "accentColor": null, "avatarColor": null, "bio": null, "status": "online",
            "customStatus": null, "isAdmin": false, "isBot": false, "discoverable": false,
            "profileUpdatedAt": 0, "createdAt": 0,
        })
    }

    fn message(id: u64, from: u64, at: i64, more: Value) -> Shared {
        let mut message = json!({
            "id": id.to_string(), "channelId": "10", "userId": from.to_string(),
            "replyToId": null, "content": "hello", "type": "user", "editedAt": null,
            "createdAt": at, "attachments": [], "embeds": [], "reactions": [],
            "user": user(&from.to_string(), "alice"),
        });
        let Value::Object(more) = more else {
            unreachable!("only objects")
        };
        message.as_object_mut().unwrap().extend(more);
        serde_json::from_value::<Message>(message).unwrap().into()
    }

    fn on_same_day(one: i64, other: i64) -> bool {
        one / DAY_MS == other / DAY_MS
    }

    /// `D` a day, `U` unread, `M` a message with a head, `m` one without.
    fn picture(messages: &[Shared], outgoing: &[Outgoing], unread: Option<u64>) -> String {
        let unread = unread.map(MessageId::new);
        let whispers = Whispers {
            replies: [].iter(),
            is_present: true,
        };
        let lines = lines(messages, outgoing.iter(), whispers, ME, unread, on_same_day);
        letters(&lines)
    }

    /// The messages with whispers at these times, which are `w`.
    fn whispered(messages: &[Shared], at: &[i64], is_present: bool) -> String {
        let replies: Vec<_> = at.iter().map(|at| whisper(*at)).collect();
        let whispers = Whispers {
            replies: replies.iter(),
            is_present,
        };
        let nothing = [].iter();
        letters(&lines(messages, nothing, whispers, ME, None, on_same_day))
    }

    fn whisper(at: i64) -> EphemeralReply {
        let reply = json!({
            "id": at.to_string(), "interactionId": "1", "command": "ping", "content": "pong",
            "createdAt": at, "channelId": "10", "user": user("7", "helper"),
        });
        serde_json::from_value(reply).unwrap()
    }

    fn letters(lines: &[Line]) -> String {
        lines
            .iter()
            .map(|line| match line {
                Line::Day(_) => 'D',
                Line::Unread(None) => 'u',
                Line::Unread(Some(_)) => 'U',
                Line::Message { has_head: true, .. } => 'M',
                Line::Message { .. } => 'm',
                Line::Outgoing { has_head: true, .. } => 'O',
                Line::Outgoing { .. } => 'o',
                Line::Whisper(_) => 'w',
            })
            .collect()
    }

    #[test]
    fn what_one_person_says_at_once_has_one_head() {
        let said = [
            message(1, 2, 0, json!({})),
            message(2, 2, GROUP_MS - 1, json!({})),
            message(3, 3, GROUP_MS, json!({})),
            message(4, 3, 2 * GROUP_MS, json!({})),
            message(5, 3, 2 * GROUP_MS, json!({ "type": "system" })),
            message(6, 3, 2 * GROUP_MS, json!({})),
        ];
        assert_eq!(picture(&said, &[], None), "DMmMMMM");
    }

    #[test]
    fn a_whisper_is_where_it_was_said_and_the_next_message_has_a_head() {
        let said = [message(1, 2, 10, json!({})), message(2, 2, 20, json!({}))];
        assert_eq!(whispered(&said, &[], true), "DMm");
        assert_eq!(whispered(&said, &[5], true), "wDMm");
        assert_eq!(whispered(&said, &[10, 11], true), "DMwwM");
        assert_eq!(whispered(&said, &[20], true), "DMmw");
        assert_eq!(whispered(&[], &[20], true), "w");
    }

    #[test]
    fn a_whisper_after_messages_that_are_not_loaded_is_not_shown() {
        let said = [message(1, 2, 10, json!({})), message(2, 2, 20, json!({}))];
        assert_eq!(whispered(&said, &[15, 30], false), "DMwM");
    }

    #[test]
    fn a_whisper_before_midnight_is_above_the_next_day() {
        let said = [
            message(1, 2, DAY_MS - 2, json!({})),
            message(2, 2, DAY_MS, json!({})),
        ];
        assert_eq!(whispered(&said, &[DAY_MS - 1], true), "DMwDM");
    }

    #[test]
    fn a_new_day_starts_anew() {
        let said = [
            message(1, 2, DAY_MS - 1, json!({})),
            message(2, 2, DAY_MS, json!({})),
        ];
        assert_eq!(picture(&said, &[], None), "DMDM");
        assert_eq!(picture(&said, &[], Some(2)), "DMUM");
        assert_eq!(picture(&said, &[], Some(1)), "UMDM");
    }

    #[test]
    fn a_webhook_with_another_name_is_somebody_else() {
        let named = |id: u64, name: &str| {
            let user = user("webhook:7", name);
            message(
                id,
                0,
                0,
                json!({ "userId": "webhook:7", "webhookId": "7", "user": user }),
            )
        };
        let said = [named(1, "a"), named(2, "a"), named(3, "b")];
        assert_eq!(picture(&said, &[], None), "DMmM");
    }

    #[test]
    fn what_is_being_sent_goes_on_where_one_stopped() {
        let place = (Kind::Channel, ConversationId::new(10));
        let sent = |at| Outgoing::new(place, "hi".into(), None, at);
        let said = [message(1, 1, 0, json!({}))];
        assert_eq!(picture(&said, &[sent(1), sent(GROUP_MS + 1)], None), "DMoO");
    }
}
