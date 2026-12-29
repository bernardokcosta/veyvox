//! What the header of a text channel has that others do not.

use dioxus::prelude::*;
use veyvox_domain::ids::{ConversationId, SpaceId};

use crate::{
    account::use_view,
    host::now_ms,
    layers::{Align, At, Dialog, Floating, Handle, Side, Width},
    parts::{HeaderButton, shapes},
    texts::use_texts,
    windows::NotificationControls,
};

/// What the channel is about: one line of it, and all in a window.
#[component]
pub(super) fn Topic(channel: String, topic: String) -> Element {
    let texts = use_texts();
    let mut is_open = use_signal(|| false);
    rsx! {
        div { class: "w-[1px] h-5 bg-border-soft mx-2 flex-shrink-0", "aria-hidden": "true" }
        button {
            r#type: "button",
            title: topic,
            "aria-label": texts.get("spaces:main.topic.show"),
            class: "min-w-0 flex-1 truncate rounded-[4px] px-1 -mx-1 text-left text-[13px] leading-tight text-txt-tertiary transition-colors hover:text-txt-secondary focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent-primary touch:min-h-10",
            onclick: move |_| is_open.set(true),
            {topic.clone()}
        }
        if is_open() {
            Dialog {
                title: texts.fill("spaces:main.topic.dialogTitle", &[("name", &channel)]),
                width: Width::Wide,
                onclose: move |()| is_open.set(false),
                p { class: "text-sm text-txt-secondary whitespace-pre-wrap break-words", {topic.clone()} }
            }
        }
    }
}

/// The bell, which opens what to be told about in the channel.
#[component]
pub(super) fn NotificationsButton(
    space: SpaceId,
    channel: ConversationId,
    name: String,
) -> Element {
    let texts = use_texts();
    let mut button = use_signal(|| None::<Handle>);
    let mut open = use_signal(|| None::<Handle>);
    let is_muted = use_view(move |world| world.is_channel_muted(space, channel, now_ms()));
    let is_muted = is_muted.unwrap_or_default();
    let mut label = texts.get("spaces:main.notificationSettings");
    if is_muted {
        let muted = texts.get("spaces:notifications.mutedIndicator");
        label = format!("{label} ({muted})");
    }
    rsx! {
        HeaderButton {
            shape: if is_muted { shapes::BELL_OFF } else { shapes::BELL },
            name: label,
            is_open: open.read().is_some(),
            onmounted: move |handle| button.set(Some(handle)),
            onclick: move |()| {
                let next = button().filter(|_| open.peek().is_none());
                open.set(next);
            },
        }
        if let Some(anchor) = open() {
            Floating {
                at: At::Element(anchor),
                side: Side::Below,
                align: Align::Center,
                ondismiss: move |()| open.set(None),
                div {
                    role: "dialog",
                    class: "w-[300px] glass rounded-lg shadow-xl p-3 animate-fade-in",
                    div { class: "px-1 pb-2 text-[14px] font-semibold text-txt-primary truncate",
                        {texts.fill("spaces:notifications.channelTitle", &[("channel", &name)])}
                    }
                    NotificationControls { space, channel: Some(channel) }
                }
            }
        }
    }
}
