//! What conversations are called, and the line that tells what was last said in them.

use dioxus::prelude::ReadableExt;
use veyvox_client::world::{Conversation, World};
use veyvox_domain::ids::UserId;
use veyvox_locale::DateStyle;
use veyvox_protocol::{
    DmPreview, MessageKind, PreviewAttachment, Removal, SystemEvent, User, is_sticker,
};

use crate::texts::Texts;

/// Everybody in a conversation but oneself.
pub(crate) fn others(world: &World, conversation: &Conversation) -> Vec<UserId> {
    let me = world.me().id;
    let members = conversation.members.iter().copied();
    members.filter(|id| *id != me).collect()
}

/// What a conversation is called.
pub(crate) fn conversation_name(
    world: &World,
    conversation: &Conversation,
    texts: Texts,
) -> String {
    let others: Vec<&str> = others(world, conversation)
        .into_iter()
        .filter_map(|id| world.person(id))
        .map(User::shown_name)
        .collect();
    if conversation.owner_id.is_none() {
        return others.first().map_or_else(
            || texts.get("dm:names.directMessage"),
            |name| (*name).to_owned(),
        );
    }
    let given = conversation.name.as_deref();
    match given.filter(|name| !name.trim().is_empty()) {
        Some(name) => name.to_owned(),
        None if others.is_empty() => texts.get("dm:names.group"),
        None => others.join(", "),
    }
}

/// Whom one writes to there, as the empty field says it.
pub(crate) fn write_to(world: &World, conversation: &Conversation, texts: Texts) -> String {
    if conversation.owner_id.is_some() {
        let given = conversation.name.as_deref();
        let given = given.filter(|name| !name.trim().is_empty());
        return given.map_or_else(|| texts.get("dm:names.theGroup"), |name| format!("#{name}"));
    }
    let partner = others(world, conversation).into_iter().next();
    let partner = partner.and_then(|id| world.person(id));
    let name = partner.map_or_else(
        || texts.get("dm:names.unknownHandle"),
        |it| it.shown_name().to_owned(),
    );
    format!("@{name}")
}

/// What was last said in a conversation, if that can be put in a line.
pub(crate) fn last_line(
    world: &World,
    conversation: &Conversation,
    texts: Texts,
) -> Option<String> {
    let message = conversation.last_message.as_ref()?;
    let author = world.person(message.user_id).map_or_else(
        || texts.get("common:states.unknown"),
        |it| it.shown_name().to_owned(),
    );
    if message.kind == MessageKind::System {
        let content = message.content.as_deref().unwrap_or_default();
        let event = serde_json::from_str(content).ok();
        return Some(event_short(event.as_ref(), &author, texts));
    }

    let text = content_line(message, texts)?;
    Some(if message.user_id == world.me().id {
        texts.fill("dm:preview.fromYou", &[("text", &text)])
    } else if conversation.owner_id.is_some() {
        texts.fill(
            "dm:preview.withSender",
            &[("name", &author), ("text", &text)],
        )
    } else {
        text
    })
}

/// When that was: the time today, and the day before.
pub(crate) fn last_time(at_ms: i64, now_ms: i64, texts: Texts) -> String {
    let catalog = texts.0.read();
    let formats = catalog.formats();
    match formats.days_until(at_ms, now_ms) {
        0.. => formats.date(at_ms, DateStyle::Time),
        -1 => formats.relative_day(at_ms, now_ms),
        _ => formats.short_date(at_ms, now_ms),
    }
}

/// How long ago that was, as short as it can be said: "5m". The day if it is long ago.
pub(crate) fn short_ago(at_ms: i64, now_ms: i64, texts: Texts) -> String {
    const MINUTE: i64 = 60_000;
    const HOUR: i64 = 60 * MINUTE;
    const DAY: i64 = 24 * HOUR;
    let ago = (now_ms - at_ms).max(0);
    let count = |key: &str, unit: i64| texts.count(key, (ago / unit).unsigned_abs());
    if ago < MINUTE {
        texts.get("dm:list.justNow")
    } else if ago < HOUR {
        count("dm:list.minutesShort", MINUTE)
    } else if ago < DAY {
        count("dm:list.hoursShort", HOUR)
    } else if ago < 7 * DAY {
        count("dm:list.daysShort", DAY)
    } else {
        texts.0.read().formats().short_date(at_ms, now_ms)
    }
}

fn content_line(message: &DmPreview, texts: Texts) -> Option<String> {
    let text = message.content.as_deref().filter(|text| !text.is_empty());
    let text = text.map(|text| {
        if is_sticker(text) {
            texts.get("chat:stickers.sticker")
        } else {
            text.to_owned()
        }
    });
    match (text, message.attachments.as_slice()) {
        (None, []) => None,
        (Some(text), []) => Some(text),
        (None, [file]) => Some(file_line(file, texts)),
        (None, files) => Some(texts.count("dm:preview.files", files.len() as u64)),
        (Some(text), files) => {
            let first = FileKind::of(&files[0]);
            let is_one_kind = files.iter().all(|file| FileKind::of(file) == first);
            let kind = if is_one_kind { first } else { FileKind::Other };
            Some(format!("{text} {}", kind.symbol()))
        }
    }
}

fn file_line(file: &PreviewAttachment, texts: Texts) -> String {
    let kind = FileKind::of(file);
    let name = match kind {
        FileKind::Picture => texts.get("dm:preview.image"),
        FileKind::Video => texts.get("dm:preview.video"),
        FileKind::Sound => texts.get("dm:preview.audio"),
        FileKind::Other => file.filename.clone(),
    };
    format!("{} {name}", kind.symbol())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FileKind {
    Picture,
    Video,
    Sound,
    Other,
}

impl FileKind {
    fn of(file: &PreviewAttachment) -> Self {
        match file.mimetype.split('/').next() {
            Some("image") => Self::Picture,
            Some("video") => Self::Video,
            Some("audio") => Self::Sound,
            _ => Self::Other,
        }
    }

    const fn symbol(self) -> &'static str {
        match self {
            Self::Picture => "📷",
            Self::Video => "🎬",
            Self::Sound => "🎵",
            Self::Other => "📎",
        }
    }
}

/// Something that happened to the conversation itself, as a sentence of its own.
pub(crate) fn event_sentence(event: Option<&SystemEvent>, actor: &str, texts: Texts) -> String {
    event_text(event, actor, true, texts)
}

/// The same in a short line.
pub(crate) fn event_short(event: Option<&SystemEvent>, actor: &str, texts: Texts) -> String {
    event_text(event, actor, false, texts)
}

/// The full sentence, or the shorter one for the list of conversations. What this version
/// does not know is never shown as it is.
fn event_text(event: Option<&SystemEvent>, actor: &str, is_full: bool, texts: Texts) -> String {
    let either = |full: &'static str, short: &'static str| if is_full { full } else { short };
    match event {
        Some(SystemEvent::CallHistory { status, .. }) => {
            texts.get(&format!("voice:history.status.{}", status.as_str()))
        }
        Some(SystemEvent::SpaceInvite { snapshot, .. }) => texts.fill(
            "dm:system.spaceInviteNamed",
            &[("spaceName", &snapshot.space_name)],
        ),
        Some(SystemEvent::MemberAdded {
            target_display_name,
            ..
        }) => texts.fill(
            either("dm:system.memberAddedToGroup", "dm:system.memberAdded"),
            &[("actor", &actor), ("target", target_display_name)],
        ),
        Some(SystemEvent::MemberRemoved {
            target_display_name,
            reason,
            ..
        }) => match reason {
            Removal::Leave => {
                texts.fill("dm:system.memberLeft", &[("target", target_display_name)])
            }
            Removal::Kick => texts.fill(
                either(
                    "dm:system.memberRemovedFromGroup",
                    "dm:system.memberRemoved",
                ),
                &[("actor", &actor), ("target", target_display_name)],
            ),
        },
        Some(SystemEvent::OwnerChanged {
            new_owner_display_name,
            ..
        }) => texts.fill(
            "dm:system.ownerChanged",
            &[("newOwner", new_owner_display_name)],
        ),
        Some(SystemEvent::NameChanged { new_name, .. }) => {
            match new_name.as_deref().filter(|name| !name.is_empty()) {
                None => texts.fill("dm:system.nameCleared", &[("actor", &actor)]),
                Some(name) => texts.fill(
                    either("dm:system.renamedTo", "dm:system.renamed"),
                    &[("actor", &actor), ("name", &name)],
                ),
            }
        }
        Some(SystemEvent::IconChanged) => texts.fill("dm:system.iconChanged", &[("actor", &actor)]),
        Some(SystemEvent::ChannelPoke {
            target_display_name,
            ..
        }) => texts.fill(
            "chat:poke.received",
            &[("actor", &actor), ("target", target_display_name)],
        ),
        Some(SystemEvent::MessagePinned { .. }) | None => texts.get("dm:system.generic"),
    }
}
