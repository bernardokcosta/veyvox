//! What the call is, how it does, and where its tiles are.

use dioxus::prelude::*;
use veyvox_call::session::{Connection, Session};

use super::{
    super::{Layout, use_look, use_phone},
    chrome::Chrome,
    grid::use_people,
};
use crate::{
    calls::use_call,
    frame::RightToggle,
    layers::{Align, At, Floating, Handle, Side, use_layers},
    parts::{HeaderButton, Icon},
    texts::use_texts,
    transfers::TransfersButton,
};

const CHAT: &str = "M20 2H4c-1.1 0-1.99.9-1.99 2L2 22l4-4h14c1.1 0 2-.9 2-2V4c0-1.1-.9-2-2-2zM6 9h12v2H6V9zm8 5H6v-2h8v2zm4-6H6V6h12v2z";
const TICK: &str = "M9 16.17L4.83 12l-1.42 1.41L9 19 21 7l-1.41-1.41z";

#[component]
pub(super) fn Header(shape: &'static str, name: String, count: &'static str) -> Element {
    let texts = use_texts();
    let chrome = use_context::<Chrome>();
    let look = use_look();
    let mut has_chat = look.has_chat;
    let is_full = (look.is_full)();
    let people = use_people();
    let (connection, has_trouble) =
        use_call(|session: &Session| (session.connection(), session.trouble().is_some()));
    let (state, color) = match connection {
        Connection::Reconnecting => ("voice:status.reconnecting", "text-status-idle"),
        _ if has_trouble => ("spaces:main.voice.connectionFailed", "text-txt-danger"),
        Connection::Connected => ("spaces:main.voice.connected", "text-status-online"),
        Connection::Connecting | Connection::None => {
            ("spaces:main.voice.connecting", "text-status-idle")
        }
    };
    let is_connected = connection == Connection::Connected && !has_trouble;
    let place = if is_full {
        format!(
            "pointer-events-none absolute inset-x-0 top-0 z-30 border-b border-tint/5 bg-gradient-to-b from-black/90 via-black/70 to-transparent {}",
            chrome.class()
        )
    } else {
        "border-b border-border-hard flex-shrink-0 bg-surface-base".to_owned()
    };
    rsx! {
        div {
            class: "h-12 px-5 flex items-center justify-between transition-opacity duration-300 {place}",
            onmousemove: move |_| chrome.hold(),
            div { class: "flex items-center gap-[10px] min-w-0",
                Icon { shape, class: "text-txt-tertiary flex-shrink-0" }
                span { class: "font-bold text-[15px] tracking-[-0.02em] text-txt-primary truncate", {name} }
                span { class: "text-xs font-medium ml-2 whitespace-nowrap {color}", {texts.get(state)} }
                if is_connected {
                    span { class: "text-xs text-txt-tertiary ml-1 whitespace-nowrap",
                        {texts.count(count, people.read().len() as u64)}
                    }
                }
            }
            div {
                class: "flex items-center gap-1 flex-shrink-0",
                class: if is_full { "pointer-events-auto" },
                LayoutButton {}
                TransfersButton {}
                HeaderButton {
                    shape: CHAT,
                    size: 22,
                    name: texts.get("voice:controls.toggleChat"),
                    is_open: has_chat(),
                    onclick: move |()| has_chat.toggle(),
                }
                RightToggle {}
            }
        }
    }
}

impl Layout {
    const ALL: [Self; 3] = [Self::Grid, Self::Stage, Self::StageSide];

    const fn text(self) -> &'static str {
        match self {
            Self::Grid => "voice:layout.grid",
            Self::Stage => "voice:layout.stage",
            Self::StageSide => "voice:layout.stageSide",
        }
    }

    const fn shape(self) -> &'static str {
        match self {
            Self::Grid => "M3 4h8v7H3V4zm10 0h8v7h-8V4zM3 13h8v7H3v-7zm10 0h8v7h-8v-7z",
            Self::Stage => "M3 4h18v10H3V4zm0 12h5v4H3v-4zm6.5 0h5v4h-5v-4zm6.5 0h5v4h-5v-4z",
            Self::StageSide => {
                "M3 4h12v16H3V4zm14 0h4v4.5h-4V4zm0 5.75h4v4.5h-4v-4.5zm0 5.75h4V20h-4v-4.5z"
            }
        }
    }
}

/// Chooses where the tiles are.
#[component]
fn LayoutButton() -> Element {
    let texts = use_texts();
    let phone = use_phone();
    let look = use_look();
    let layers = use_layers();
    let mut button = use_signal(|| None::<Handle>);
    let mut open = use_signal(|| None::<Handle>);
    let chosen = phone.choices().read().layout;
    let choose = move |layout| {
        let mut focus = look.focus;
        phone.choose(|choices| choices.layout = layout);
        // One large tile covers every layout.
        focus.set(None);
        open.set(None);
    };
    rsx! {
        HeaderButton {
            shape: chosen.shape(),
            size: 20,
            name: texts.get("voice:layout.title"),
            is_open: open.read().is_some(),
            onmounted: move |handle| button.set(Some(handle)),
            onclick: move |()| {
                layers.press_opener(button.peek().as_ref());
                let next = button().filter(|_| open.peek().is_none());
                open.set(next);
            },
        }
        if let Some(at) = open() {
            Floating {
                at: At::Element(at),
                side: Side::Below,
                align: Align::Center,
                gap: 8.0,
                ondismiss: move |()| open.set(None),
                div {
                    role: "menu",
                    "aria-label": texts.get("voice:layout.title"),
                    class: "glass rounded-md p-1.5 min-w-[200px]",
                    for layout in Layout::ALL {
                        button {
                            key: "{layout.text()}",
                            r#type: "button",
                            role: "menuitemradio",
                            "aria-checked": "{layout == chosen}",
                            class: "w-full text-left px-2 py-1.5 text-sm rounded-sm flex items-center gap-2 hover:bg-accent-primary hover:text-white touch:min-h-10",
                            class: if layout == chosen { "text-txt-primary font-semibold" } else { "text-txt-secondary" },
                            onclick: {
                                let mut choose = choose;
                                move |_| choose(layout)
                            },
                            Icon { shape: layout.shape(), size: 16, class: "flex-shrink-0" }
                            span { class: "flex-1", {texts.get(layout.text())} }
                            if layout == chosen {
                                Icon { shape: TICK, size: 14, class: "flex-shrink-0" }
                            }
                        }
                    }
                }
            }
        }
    }
}
