//! The small tiles beside a large one, and what shows and hides them.

use dioxus::prelude::*;

use super::{super::tiles::Zone, chrome::Chrome, grid::Moving};
use crate::{layers::use_row, parts::Icon, texts::use_texts};

const PEOPLE: &str = "M14 8.00598C14 10.211 12.206 12.006 10 12.006C7.795 12.006 6 10.211 6 8.00598C6 5.80098 7.794 4.00598 10 4.00598C12.206 4.00598 14 5.80098 14 8.00598ZM2 19.006C2 15.473 5.29 13.006 10 13.006C14.711 13.006 18 15.473 18 19.006V20.006H2V19.006ZM20 20.006H22V19.006C22 16.451 20.178 14.471 17.532 13.471C19.461 14.601 20 16.561 20 19.006V20.006Z";

/// Where the strip is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "each is true or not on its own"
)]
pub(super) struct Strip {
    /// Down the right edge, and not along the bottom.
    pub(super) is_beside: bool,
    pub(super) is_hidden: bool,
    /// The call covers the screen, and its controls float over the tiles.
    pub(super) is_over: bool,
    /// Tiles can be dropped on it.
    pub(super) is_zone: bool,
}

/// How a tile in it is as large as it can be. Margins keep them in the middle without
/// cutting off the first ones once there are too many.
pub(super) const fn thumbnail(is_beside: bool) -> &'static str {
    if is_beside {
        "w-full aspect-video flex-shrink-0 first:mt-auto last:mb-auto"
    } else {
        "h-full aspect-video flex-shrink-0 first:ml-auto last:mr-auto"
    }
}

#[component]
pub(super) fn StripView(
    strip: Strip,
    moving: Moving,
    onhide: Callback<bool>,
    children: Element,
) -> Element {
    let Strip {
        is_beside,
        is_hidden,
        is_over,
        is_zone,
    } = strip;
    let texts = use_texts();
    let chrome = use_context::<Chrome>();
    let label = texts.get(if is_hidden {
        "voice:grid.showMembers"
    } else {
        "voice:grid.hideMembers"
    });
    let arrow = match (is_beside, is_hidden) {
        (true, true) => "M14 7l-5 5 5 5z",
        (true, false) => "M10 7l5 5-5 5z",
        (false, true) => "M7 14l5-5 5 5z",
        (false, false) => "M7 10l5 5 5-5z",
    };
    let around = match (is_over, is_hidden, is_beside) {
        (false, _, _) => String::new(),
        (true, false, _) => format!("pointer-events-none transition-opacity {}", chrome.class()),
        (true, true, true) => format!(
            "pointer-events-none transition-opacity absolute right-3 inset-y-0 z-10 {}",
            chrome.class()
        ),
        (true, true, false) => format!(
            "pointer-events-none transition-opacity absolute inset-x-0 bottom-24 z-10 {}",
            chrome.class()
        ),
    };
    let button = match (is_over, chrome.is_shown()) {
        (false, _) => "bg-black/50 hover:bg-black/70",
        (true, true) => "glass-bubble pointer-events-auto",
        (true, false) => "glass-bubble pointer-events-none",
    };
    rsx! {
        div {
            class: "flex justify-center flex-shrink-0 {around}",
            class: if is_beside { "items-center px-1" } else { "py-1" },
            onmousemove: move |_| {
                if is_over {
                    chrome.hold();
                }
            },
            button {
                r#type: "button",
                class: "rounded-full flex items-center gap-2 text-white/60 hover:text-white transition-colors text-xs {button}",
                class: if is_beside { "px-1 py-3 flex-col" } else { "px-4 py-1" },
                "aria-expanded": "{!is_hidden}",
                title: "{label}",
                onclick: move |event| {
                    event.stop_propagation();
                    onhide.call(!is_hidden);
                },
                Icon { shape: arrow, size: 14 }
                Icon { shape: PEOPLE, size: 14 }
                if !is_beside {
                    span { "{label}" }
                }
            }
        }
        if !is_hidden {
            if is_zone {
                ZoneView {
                    moving,
                    zone: Zone::Strip,
                    class: class(is_beside, is_over),
                    {children}
                }
            } else {
                div { class: class(is_beside, is_over), {children} }
            }
        }
    }
}

fn class(is_beside: bool, is_over: bool) -> String {
    let place = match (is_beside, is_over) {
        (true, true) => {
            // Clear of the header above and the bar below.
            "w-[200px] max-w-[25%] min-w-[120px] flex-col overflow-y-auto pt-14 pb-24"
        }
        (true, false) => "w-[200px] max-w-[25%] min-w-[120px] flex-col overflow-y-auto",
        (false, _) => "h-[120px] max-h-[20vh] min-h-[80px] items-center overflow-x-auto",
    };
    format!("flex-shrink-0 flex gap-2 p-2 bg-surface-base/50 no-scrollbar {place}")
}

/// Somewhere that tiles can be dropped.
#[component]
pub(super) fn ZoneView(moving: Moving, zone: Zone, class: String, children: Element) -> Element {
    let row = use_row(moving, super::grid::Spot::Zone(zone));
    let is_target = moving.target() == Some(super::grid::Spot::Zone(zone));
    rsx! {
        div {
            class: "{class}",
            class: if is_target { "ring-2 ring-inset ring-accent-primary" },
            onmounted: move |event| row.call(event),
            {children}
        }
    }
}
