//! Where the pickers are: above the field to write in, and next to a message.

use dioxus::prelude::*;

use super::{
    HEART,
    emojis::EmojiPicker,
    gifs::{GifPicker, GifSearch},
    stickers::StickerPicker,
};
use crate::{
    layers::{Align, At, Floating, Handle, Room, Sheet, Side},
    layout::use_layout,
    parts::Icon,
    texts::use_texts,
};

/// What somebody can choose from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Tab {
    Gifs,
    Emojis,
    Stickers,
}

/// What was chosen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Picked {
    /// Goes into the text.
    Emoji(String),
    /// Is a message of its own: an address, or a sticker as it is written.
    Message(String),
}

/// All pickers, above the button that opened them.
#[component]
pub(crate) fn InputPicker(
    at: Handle,
    tab: Signal<Option<Tab>>,
    onpick: Callback<Picked>,
) -> Element {
    let texts = use_texts();
    let search: GifSearch = use_context();
    let mut tab = tab;
    let Some(open) = tab() else {
        return rsx! {};
    };
    let gifs = search.is_there().then_some(Tab::Gifs);
    let tabs = gifs.into_iter().chain([Tab::Emojis, Tab::Stickers]);
    let send = use_callback(move |text| onpick.call(Picked::Message(text)));
    let class = if open == Tab::Stickers {
        "w-fit animate-slide-up max-h-[min(500px,calc(100vh-24px))]"
    } else {
        "w-fit animate-slide-up max-h-[435px]"
    };
    rsx! {
        Frame {
            at: At::Element(at),
            side: Side::Above,
            align: Align::End,
            class,
            onclose: move |()| tab.set(None),
            top: rsx! {
                div { class: "flex items-center gap-0.5 px-2 pt-2 pb-1",
                    for one in tabs {
                        TabButton {
                            key: "{one:?}",
                            name: texts.get(match one {
                                Tab::Gifs => "chat:composer.gif",
                                Tab::Emojis => "chat:composer.emoji",
                                Tab::Stickers => "chat:stickers.title",
                            }),
                            has_heart: one == Tab::Stickers,
                            is_open: one == open,
                            onclick: move |()| tab.set(Some(one)),
                        }
                    }
                }
            },
            match open {
                Tab::Gifs => rsx! {
                    GifPicker { onpick: send }
                },
                Tab::Emojis => rsx! {
                    EmojiPicker { onpick: move |emoji| onpick.call(Picked::Emoji(emoji)) }
                },
                Tab::Stickers => rsx! {
                    StickerPicker { onpick: send, can_manage: true }
                },
            }
        }
    }
}

/// What a picker is in: next to what opened it, or at the lower edge of a phone.
#[component]
fn Frame(
    at: At,
    side: Side,
    align: Align,
    /// What it is called for whoever cannot see it.
    #[props(default)]
    name: Option<String>,
    /// How it looks next to something.
    class: &'static str,
    /// Stands above the picker.
    #[props(default = VNode::empty())]
    top: Element,
    onclose: Callback<()>,
    children: Element,
) -> Element {
    if use_layout().is_pocket() {
        return rsx! {
            Sheet { name, class: "glass-modal", room: Room::Half, top, onclose, {children} }
        };
    }
    rsx! {
        Floating { at, side, align, ondismiss: onclose,
            div {
                role: name.is_some().then_some("dialog"),
                "aria-label": name,
                class: "glass rounded-xl overflow-hidden flex flex-col {class}",
                {top}
                div { class: "flex-1 min-h-0 overflow-hidden flex flex-col", {children} }
            }
        }
    }
}

/// The emojis and stickers to react with, next to the button that opened them.
#[component]
pub(crate) fn ReactionPicker(at: At, onpick: Callback<String>, onclose: Callback<()>) -> Element {
    let texts = use_texts();
    let mut has_stickers = use_signal(|| false);
    rsx! {
        Frame {
            at,
            side: Side::Below,
            align: Align::End,
            name: texts.get("common:actions.addReaction"),
            class: "max-h-[calc(100vh-16px)] animate-slide-up",
            onclose,
            top: rsx! {
                div { class: "flex shrink-0 items-center gap-1 px-2 pt-2 pb-1",
                    TabButton {
                        name: texts.get("chat:composer.emoji"),
                        is_open: !has_stickers(),
                        onclick: move |()| has_stickers.set(false),
                    }
                    TabButton {
                        name: texts.get("chat:stickers.title"),
                        has_heart: true,
                        is_open: has_stickers(),
                        onclick: move |()| has_stickers.set(true),
                    }
                }
            },
            if has_stickers() {
                StickerPicker { onpick, can_manage: false }
            } else {
                EmojiPicker { onpick }
            }
        }
    }
}

/// All emojis, below what one is chosen for.
#[component]
pub(crate) fn OneEmoji(
    at: Handle,
    name: String,
    onpick: Callback<String>,
    onclose: Callback<()>,
) -> Element {
    rsx! {
        Frame {
            at: At::Element(at),
            side: Side::Below,
            align: Align::Start,
            name,
            class: "max-h-[calc(100vh-16px)]",
            onclose,
            EmojiPicker { onpick }
        }
    }
}

#[component]
fn TabButton(
    name: String,
    #[props(default)] has_heart: bool,
    is_open: bool,
    onclick: Callback<()>,
) -> Element {
    rsx! {
        button {
            r#type: "button",
            title: "{name}",
            "aria-label": "{name}",
            "aria-pressed": "{is_open}",
            class: "flex items-center justify-center rounded-md font-medium transition-colors touch:min-h-10",
            class: if has_heart { "px-2.5 py-1 touch:min-h-10" } else { "px-3 py-1 text-[13px]" },
            class: if is_open {
                "bg-interactive-selected text-txt-primary"
            } else {
                "text-txt-tertiary hover:text-txt-secondary hover:bg-interactive-hover"
            },
            onclick: move |_| onclick.call(()),
            if has_heart {
                Icon { shape: HEART, size: 16 }
            } else {
                {name.clone()}
            }
        }
    }
}
