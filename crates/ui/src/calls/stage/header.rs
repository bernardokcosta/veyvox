//! What the call is, how it does, and where its tiles are.

use dioxus::prelude::*;
use veyvox_call::session::{Connection, Session};

use super::{
    super::use_look,
    bar::{FILL, FILL_NO_MORE},
    chrome::Chrome,
    grid::use_people,
    view::ViewButton,
};
use crate::{
    calls::use_call,
    frame::RightToggle,
    parts::{HeaderButton, Icon},
    texts::use_texts,
    transfers::TransfersButton,
};

const CHAT: &str = "M20 2H4c-1.1 0-1.99.9-1.99 2L2 22l4-4h14c1.1 0 2-.9 2-2V4c0-1.1-.9-2-2-2zM6 9h12v2H6V9zm8 5H6v-2h8v2zm4-6H6V6h12v2z";

#[component]
pub(super) fn Header(shape: &'static str, name: String, count: &'static str) -> Element {
    let texts = use_texts();
    let chrome = use_context::<Chrome>();
    let look = use_look();
    let mut has_chat = look.has_chat;
    let mut fills = look.is_full;
    let is_full = fills();
    let mut is_menu_open = use_signal(|| false);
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
            if is_menu_open() {
                "opacity-100"
            } else {
                chrome.class()
            }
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
                ViewButton { onopen: move |is_open| is_menu_open.set(is_open) }
                HeaderButton {
                    shape: if is_full { FILL_NO_MORE } else { FILL },
                    name: texts
                        .get(
                            if is_full { "voice:controls.exitFullscreen" } else { "voice:controls.fullscreen" },
                        ),
                    onclick: move |()| fills.toggle(),
                }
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
