//! What a server tells by way of a push, and how it reads. See `docs/systems/push.md`.

use serde::Deserialize;
use veyvox_domain::ids::{ConversationId, MessageId, SpaceId, UserId};
use veyvox_ui::{About, Notice, PushWords};

/// The version of what is said. A later one is not understood.
const VERSION: u32 = 1;
/// What is about a person begins its tag with this.
const FRIEND: &str = "friend:";

#[derive(Deserialize)]
struct Head {
    v: u32,
}

#[derive(Debug, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
enum Push {
    Message {
        id: MessageId,
        channel_id: ConversationId,
        space_id: Option<SpaceId>,
        author_name: String,
        channel_name: Option<String>,
        space_name: Option<String>,
        text: Option<String>,
        sticker: bool,
    },
    IncomingCall {
        channel_id: ConversationId,
        caller_name: String,
    },
    MissedCall {
        channel_id: ConversationId,
        caller_name: String,
    },
    FriendRequest {
        tag: String,
        from_name: String,
    },
}

/// What to do about it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Told {
    Show(Notice),
    /// The same, in place of the call that rang. It makes no noise.
    Missed(Notice),
}

/// `None` if it cannot be understood.
pub(crate) fn read(text: &[u8], words: &PushWords) -> Option<Told> {
    let head: Head = serde_json::from_slice(text).ok()?;
    if head.v != VERSION {
        return None;
    }
    let notice = |title, text, about| Notice { title, text, about };
    Some(match serde_json::from_slice(text).ok()? {
        Push::Message {
            id,
            channel_id,
            space_id,
            author_name,
            channel_name,
            space_name,
            text,
            sticker,
        } => {
            let title = match (channel_name, space_name) {
                (Some(channel), Some(space)) => format!("{author_name} (#{channel}, {space})"),
                (Some(group), None) => format!("{author_name} ({group})"),
                (None, _) => author_name,
            };
            let instead = if sticker {
                &words.sticker
            } else {
                &words.attachment_only
            };
            let text = text
                .filter(|text| !text.is_empty())
                .unwrap_or_else(|| instead.clone());
            Told::Show(notice(
                title,
                text,
                About::Message {
                    conversation: channel_id,
                    space: space_id,
                    id,
                    // The server does not say, and by itself it tells of nothing else. It only
                    // decides which kind it is in the settings of the phone.
                    is_mention: space_id.is_some(),
                },
            ))
        }
        Push::IncomingCall {
            channel_id,
            caller_name,
        } => Told::Show(notice(
            words.call_title.clone(),
            fill(&words.call_body, &caller_name),
            About::Call(channel_id),
        )),
        Push::MissedCall {
            channel_id,
            caller_name,
        } => Told::Missed(notice(
            words.missed_call_title.clone(),
            caller_name,
            About::Call(channel_id),
        )),
        Push::FriendRequest { tag, from_name } => {
            let id: UserId = tag.strip_prefix(FRIEND)?.parse().ok()?;
            Told::Show(notice(
                words.friend_title.clone(),
                fill(&words.friend_body, &from_name),
                About::Friend(id),
            ))
        }
    })
}

fn fill(text: &str, name: &str) -> String {
    text.replace("{{name}}", name)
}

/// Whether one that is there says this already, or something newer about the same.
pub(crate) fn is_there(new: About, there: About) -> bool {
    match (new, there) {
        (
            About::Message {
                conversation, id, ..
            },
            About::Message {
                conversation: there,
                id: last,
                ..
            },
        ) => conversation == there && last >= id,
        (new, there) => new == there,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words() -> PushWords {
        PushWords {
            is_silent: false,
            attachment_only: "a file".into(),
            sticker: "a sticker".into(),
            call_title: "Call".into(),
            call_body: "{{name}} calls".into(),
            missed_call_title: "Missed".into(),
            friend_title: "Friend".into(),
            friend_body: "{{name}} asks".into(),
        }
    }

    fn message(change: &[(&str, serde_json::Value)]) -> Option<Told> {
        let mut push = serde_json::json!({
            "v": 1, "kind": "message", "tag": "msg:5", "id": "9", "channelId": "5",
            "spaceId": "3", "authorName": "Bob", "channelName": "general",
            "spaceName": "Team", "text": "Hello", "sticker": false,
        });
        for (name, value) in change {
            push[*name] = value.clone();
        }
        read(push.to_string().as_bytes(), &words())
    }

    fn shown(told: Option<Told>) -> (String, String) {
        match told {
            Some(Told::Show(notice) | Told::Missed(notice)) => (notice.title, notice.text),
            None => panic!("not understood"),
        }
    }

    #[test]
    fn a_message_says_who_wrote_and_where() {
        let null = serde_json::Value::Null;
        let texts = |title: &str, text: &str| (title.to_owned(), text.to_owned());

        assert_eq!(shown(message(&[])), texts("Bob (#general, Team)", "Hello"));
        let group = message(&[("spaceId", null.clone()), ("spaceName", null.clone())]);
        assert_eq!(shown(group), texts("Bob (general)", "Hello"));
        let direct = [
            ("spaceId", null.clone()),
            ("spaceName", null.clone()),
            ("channelName", null.clone()),
        ];
        assert_eq!(shown(message(&direct)), texts("Bob", "Hello"));
        let file = message(&[("text", null.clone())]);
        assert_eq!(shown(file).1, "a file");
        let sticker = message(&[("text", null), ("sticker", true.into())]);
        assert_eq!(shown(sticker).1, "a sticker");
    }

    #[test]
    fn a_call_and_a_request_say_the_name() {
        let call = |kind: &str| {
            let push = format!(
                r#"{{"v":1,"kind":"{kind}","tag":"call:5","channelId":"5","callerName":"Bob"}}"#
            );
            read(push.as_bytes(), &words()).unwrap()
        };
        let about = About::Call("5".parse().unwrap());

        let Told::Show(ring) = call("incoming_call") else {
            panic!("it rings");
        };
        assert_eq!((ring.text.as_str(), ring.about), ("Bob calls", about));
        let Told::Missed(missed) = call("missed_call") else {
            panic!("it does not ring");
        };
        assert_eq!((missed.text.as_str(), missed.about), ("Bob", about));

        let asks = br#"{"v":1,"kind":"friend_request","tag":"friend:7","fromName":"Bob"}"#;
        assert_eq!(shown(read(asks, &words())).1, "Bob asks");
    }

    #[test]
    fn what_a_later_server_says_is_left_out() {
        assert_eq!(message(&[("v", 2.into())]), None);
        assert_eq!(message(&[("kind", "poke".into())]), None);
        assert_eq!(read(b"no", &words()), None);
    }

    #[test]
    fn an_older_message_does_not_take_the_place_of_a_newer_one() {
        let about = |conversation: &str, id: &str, is_mention| About::Message {
            conversation: conversation.parse().unwrap(),
            space: None,
            id: id.parse().unwrap(),
            is_mention,
        };

        assert!(is_there(about("5", "9", true), about("5", "9", false)));
        assert!(is_there(about("5", "8", true), about("5", "9", true)));
        assert!(!is_there(about("5", "10", true), about("5", "9", true)));
        assert!(!is_there(about("6", "9", true), about("5", "9", true)));
    }
}
