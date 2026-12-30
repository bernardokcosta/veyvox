//! The pinned messages of a conversation, behind a button of its header.

use dioxus::prelude::*;
use veyvox_client::{
    api::Kind,
    world::{World, history::Shared, kept::can_unpin},
};
use veyvox_domain::ids::{ConversationId, MessageId};
use veyvox_locale::DateStyle;
use veyvox_protocol::PinnedMessage;

use super::{Jump, Rights, menu::pin, people::Head, previews::card_text, use_part, use_talk};
use crate::{
    desk::{Desk, use_desk},
    layers::{Align, At, Floating, Handle, Side},
    parts::{Avatar, HeaderButton, shapes, shortened},
    texts::use_texts,
};

/// A pinned message, as the list shows it.
#[derive(Debug, Clone, PartialEq)]
struct Pinned {
    id: MessageId,
    head: Head,
    message: Shared,
    can_unpin: bool,
}

impl Pinned {
    fn of(world: &World, rights: Rights, pinned: &PinnedMessage) -> Self {
        let message = Shared::from(pinned.message.clone());
        let can_unpin = !rights.is_over
            && can_unpin(pinned, world.me().id, rights.can_manage || rights.can_pin());
        Self {
            id: pinned.pin.message_id,
            head: Head::of(world, &message),
            message,
            can_unpin,
        }
    }
}

/// Says to everybody that the pins were seen: here, and in the other sessions.
fn see(desk: Desk, (kind, place): (Kind, ConversationId), until: i64) {
    desk.change(|world| {
        world.see_pins(place, until);
        Vec::new()
    });
    desk.request(move |api| async move { api.see_pins(kind, place, until).await });
}

/// Opens the pinned messages. Says how many there are, and whether somebody else pinned one
/// since they were last looked at.
#[component]
pub(crate) fn Pins() -> Element {
    let texts = use_texts();
    let desk = use_desk();
    let talk = use_talk();
    let mut open = use_signal(|| None::<Handle>);
    let mut button = use_signal(|| None::<Handle>);
    let count = use_part(|world, place| world.pins(place).len()).unwrap_or_default();
    let unseen = use_part(veyvox_client::world::World::unseen_pins).flatten();
    let unseen = use_memo(use_reactive!(|unseen| unseen));

    // Shown is seen, also what arrives while the list is open.
    use_effect(move || {
        let kind = talk.rights.peek().kind;
        if let (true, Some(until), Some(kind)) = (open.read().is_some(), unseen(), kind) {
            see(desk, (kind, talk.place), until);
        }
    });

    rsx! {
        HeaderButton {
            shape: shapes::PIN,
            size: 20,
            name: texts.get(if unseen().is_some() { "chat:pins.titleUnseen" } else { "chat:pins.title" }),
            is_open: open.read().is_some(),
            onmounted: move |handle| button.set(Some(handle)),
            onclick: move |()| {
                let next = button().filter(|_| open.peek().is_none());
                open.set(next);
            },
            if count > 0 {
                span { class: "absolute -top-0.5 -right-0.5 min-w-[16px] h-4 px-0.5 rounded-full bg-accent-primary text-white text-[10px] font-semibold flex items-center justify-center",
                    {shortened(u32::try_from(count).unwrap_or(u32::MAX))}
                }
            }
            if unseen().is_some() {
                span { class: "absolute bottom-0.5 right-0.5 w-2.5 h-2.5 rounded-full bg-accent-rose border-2 border-surface-chat" }
            }
        }
        if let Some(at) = open() {
            List { at, onclose: move |()| open.set(None) }
        }
    }
}

#[component]
fn List(at: Handle, onclose: Callback<()>) -> Element {
    let texts = use_texts();
    let desk = use_desk();
    let talk = use_talk();
    let jump = use_context::<Jump>();
    let rights = talk.rights;
    let pins = use_part(move |world, place| {
        let rights = *rights.read();
        let pins = world.pins(place).iter();
        pins.map(|pinned| Pinned::of(world, rights, pinned))
            .collect::<Vec<_>>()
    });
    let pins = pins.unwrap_or_default();
    let title = texts.get("chat:pins.title");
    let place = talk.place;
    rsx! {
        Floating {
            at: At::Element(at),
            side: Side::Below,
            align: Align::Center,
            ondismiss: onclose,
            div {
                role: "dialog",
                "aria-label": "{title}",
                class: "glass w-[380px] max-w-[calc(100vw-16px)] max-h-[min(500px,70vh)] overflow-y-auto rounded-xl py-1.5",
                div { class: "px-3 py-2 text-[11px] font-semibold uppercase tracking-wider text-txt-tertiary",
                    "{title} · {pins.len()}"
                }
                if pins.is_empty() {
                    div { class: "px-3 py-6 text-sm text-txt-tertiary text-center",
                        {texts.get("chat:pins.empty")}
                    }
                }
                for pinned in pins {
                    Line {
                        key: "{pinned.id}",
                        pinned: pinned.clone(),
                        onjump: move |()| {
                            jump.to(pinned.id);
                            onclose.call(());
                        },
                        onunpin: move |()| {
                            if let Some(kind) = rights.peek().kind {
                                pin(desk, (kind, place), pinned.id, false);
                            }
                        },
                    }
                }
            }
        }
    }
}

#[component]
fn Line(pinned: Pinned, onjump: Callback<()>, onunpin: Callback<()>) -> Element {
    let texts = use_texts();
    let Pinned {
        head,
        message,
        can_unpin,
        ..
    } = pinned;
    let text = message.content.clone().filter(|text| !text.is_empty());
    let text = text
        .or_else(|| Some(card_text(&message.embeds)).filter(|text| !text.is_empty()))
        .unwrap_or_else(|| texts.get("chat:pins.attachmentOnly"));
    rsx! {
        div { class: "w-full px-3 py-2.5 hover:bg-interactive-hover transition-colors flex items-start gap-2.5 group/pin",
            button {
                r#type: "button",
                title: texts.get("chat:pins.jump"),
                class: "flex-1 min-w-0 text-left flex items-start gap-2.5",
                onclick: move |_| onjump.call(()),
                div { class: "flex-shrink-0 mt-0.5",
                    Avatar {
                        picture: head.picture,
                        name: head.named.name.clone(),
                        id: head.id,
                        color: head.color,
                        size: 28,
                    }
                }
                div { class: "flex-1 min-w-0",
                    div { class: "flex items-baseline gap-1.5",
                        span { class: "text-[13px] font-semibold text-txt-primary truncate", {head.named.name} }
                        span { class: "text-[10px] text-txt-tertiary flex-shrink-0",
                            {texts.date(message.created_at, DateStyle::DateTime)}
                        }
                    }
                    div { class: "text-[13px] text-txt-secondary leading-[1.4] line-clamp-2 mt-0.5", {text} }
                }
            }
            if can_unpin {
                button {
                    r#type: "button",
                    title: texts.get("chat:menu.unpinMessage"),
                    class: "flex-shrink-0 mt-1 px-2 h-7 text-[12px] text-txt-tertiary hover:text-txt-danger hover:bg-interactive-hover rounded transition-colors opacity-0 group-hover/pin:opacity-100 focus-visible:opacity-100 touch:h-10 touch:opacity-100",
                    onclick: move |_| onunpin.call(()),
                    {texts.get("chat:pins.unpin")}
                }
            }
        }
    }
}
