//! The call as it is looked at: everybody in it, what they show, and what is done with it.

mod bar;
mod chrome;
mod game;
mod grid;
mod header;
mod health;
mod marks;
mod own_view;
mod person;
mod pocket;
mod stream;
mod strip;
mod watchers;

use dioxus::prelude::*;
use veyvox_domain::ids::ConversationId;

use self::{bar::Bar, chrome::use_chrome, grid::Grid, header::Header};
pub(crate) use self::{
    bar::OnlyPictures, grid::use_people as use_people_of_call, pocket::PocketStage,
};
use super::{
    tiles::{SlotKey, Zone},
    use_look,
};
use crate::{
    layers::{Item, action},
    parts::{Icon, shapes::CLOSE},
    talk::Conversation,
    texts::{Texts, use_texts},
};

/// Tiles beside each other.
const SQUARES: &str = "M3 3h8v8H3V3zm0 10h8v8H3v-8zm10-10h8v8h-8V3zm0 10h8v8h-8v-8z";

/// How a tile is shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "each is true or not on its own"
)]
struct Showing {
    /// It is the one that is looked at.
    is_large: bool,
    /// Nothing moves in it by itself.
    is_still: bool,
    /// The call covers the screen with it: how what floats over it looks at the moment.
    floats: Option<&'static str>,
    /// What floats over it cannot be seen at the moment.
    is_faded: bool,
    /// A button in its corner shows it on the whole screen.
    can_fill: bool,
    /// A button in it does only its own work, and does not make it the large one.
    keeps_place: bool,
}

/// The first line of the menu of a tile: where else it can be.
#[derive(Clone, Copy, PartialEq)]
struct Lead {
    key: SlotKey,
    zone: Zone,
    onmove: Callback<(SlotKey, Zone)>,
}

impl Lead {
    fn item(self, texts: Texts) -> Item {
        let Self { key, zone, onmove } = self;
        let label = match zone {
            Zone::Stage => "voice:layout.moveToStage",
            Zone::Strip => "voice:layout.moveToStrip",
        };
        action(texts.get(label), SQUARES, move || onmove.call((key, zone)))
    }
}

/// The call of this client, in a voice channel or a conversation.
#[component]
pub(crate) fn CallStage(
    id: ConversationId,
    /// The icon before the name.
    shape: &'static str,
    name: String,
    /// The text that counts the people.
    count: &'static str,
    /// What the empty field of the chat says.
    placeholder: String,
) -> Element {
    let look = use_look();
    let is_full = look.is_full;
    let chrome = use_chrome(is_full.into());
    let has_chat = look.has_chat;
    rsx! {
        div {
            class: "group/voice flex-1 flex flex-col bg-surface-base min-w-0 min-h-0 relative overflow-hidden",
            onmousemove: move |_| {
                if is_full() {
                    chrome.show();
                }
            },
            onmousedown: move |_| {
                if is_full() {
                    chrome.show();
                }
            },
            if !is_full() {
                Header { shape, name: name.clone(), count }
            }
            div { class: "flex-1 flex overflow-hidden min-h-0",
                div {
                    "data-theme": "dark",
                    class: "theme-dark bg-surface-base flex-1 min-h-0 min-w-0 flex relative",
                    class: if !is_full() { "pb-20" },
                    if is_full() {
                        Header { shape, name, count }
                    }
                    Grid {}
                    Bar {}
                }
                if has_chat() {
                    Chat { id, placeholder }
                }
            }
        }
    }
}

/// What is written beside the call.
#[component]
fn Chat(id: ConversationId, placeholder: String) -> Element {
    let texts = use_texts();
    let look = use_look();
    let mut has_chat = look.has_chat;
    rsx! {
        div { class: "relative w-[340px] min-w-[280px] max-w-[42%] min-h-0 flex-shrink-0 overflow-hidden bg-surface-chat flex flex-col border-l border-border-soft",
            for id in [id] {
                Conversation { key: "{id}", place: id, placeholder: placeholder.clone(),
                    div { class: "h-12 px-4 flex items-center justify-between shadow-header flex-shrink-0",
                        span { class: "font-bold text-txt-primary text-[16px]", {texts.get("voice:chatPanel.title")} }
                        button {
                            r#type: "button",
                            class: "w-7 h-7 flex items-center justify-center text-txt-tertiary hover:text-txt-primary transition-colors rounded touch-hit",
                            title: texts.get("voice:chatPanel.close"),
                            onclick: move |_| has_chat.set(false),
                            Icon { shape: CLOSE, size: 18 }
                        }
                    }
                }
            }
        }
    }
}
