//! What a notification says.

use veyvox_client::world::World;
use veyvox_domain::{
    ids::ConversationId,
    mentions::{Part, parts},
};
use veyvox_protocol::{Message, MessageKind, User, is_sticker};

use super::event_of;
use crate::{
    system::{About, Notice},
    talk::{Mentioned, author, card_text, mentioned_person, mentioned_role},
    text::emoji::with_emojis_in_source,
    texts::Texts,
    wording::event_short,
};

/// So many letters of a message are shown.
const MOST: usize = 100;
/// The signs of Markdown. Without them its text reads as it was meant.
const MARKS: [char; 9] = ['*', '_', '~', '`', '>', '#', '-', '[', ']'];

/// Who wrote, and where if that is not clear.
pub(super) fn title(world: &World, message: &Message, texts: Texts) -> String {
    let id = message.place.channel_id;
    let mut author = author(world, message).name;
    if author.is_empty() {
        author = texts.get("chat:notification.unknownSender");
    }
    if let Some((space, channel)) = world.channel(id) {
        return format!("{author} (#{}, {})", channel.name, space.space.name);
    }
    let group = world.conversation(id).filter(|it| it.owner_id.is_some());
    match group.and_then(|group| group.name.as_deref()) {
        Some(name) if !name.is_empty() => format!("{author} ({name})"),
        _ => author,
    }
}

/// What a message says, in a line.
pub(super) fn text(world: &World, message: &Message, texts: Texts) -> String {
    if message.kind == MessageKind::System {
        let actor = author(world, message).name;
        return event_short(event_of(message).as_ref(), &actor, texts);
    }
    let written = message.content.clone().filter(|text| !text.is_empty());
    let text = written.unwrap_or_else(|| card_text(&message.embeds));
    if text.is_empty() {
        return texts.get("chat:notification.attachmentOnly");
    }
    if is_sticker(&text) {
        return texts.get("chat:stickers.sticker");
    }

    let place = message.place.channel_id;
    let mut line = String::new();
    for part in parts(&text) {
        let shown = |mentioned, unknown| match mentioned {
            Mentioned::Known(named) => format!("@{}", named.name),
            Mentioned::Unknown(_) => format!("@{}", texts.get(unknown)),
        };
        line.push_str(&match part {
            Part::Text(text) => with_emojis_in_source(text).replace(MARKS, ""),
            Part::Everyone(name) => name.to_owned(),
            Part::User(id, _) => shown(
                mentioned_person(world, place, id),
                "chat:message.mention.unknownUser",
            ),
            Part::Role(role, _) => {
                let owner = texts.get("spaces:members.groups.owner");
                shown(
                    mentioned_role(world, place, role, &owner),
                    "chat:message.mention.unknownRole",
                )
            }
        });
    }
    line.chars().take(MOST).collect()
}

pub(super) fn friend_request(user: &User, texts: Texts) -> Notice {
    let name = user.shown_name();
    Notice {
        title: texts.get("social:notification.requestTitle"),
        text: texts.fill("social:notification.requestBody", &[("name", &name)]),
        about: About::Friend(user.id),
    }
}

pub(super) fn call(id: ConversationId, caller: &str, texts: Texts) -> Notice {
    Notice {
        title: texts.get("voice:incomingCall.notificationTitle"),
        text: texts.fill("voice:incomingCall.notificationBody", &[("name", &caller)]),
        about: About::Call(id),
    }
}
