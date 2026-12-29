use dioxus::prelude::*;

use crate::{
    layers::{Dialog, OnPhone, Width},
    windows::{PinArea, use_is_covered, use_windows},
};

/// A page of a small window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Page {
    Overview,
    Permissions,
    Webhooks,
}

/// The settings of something small. The pages are on the left if there are several, and
/// what is in it is the one that is open.
#[component]
pub(super) fn Pages(
    title: String,
    /// With what they are called.
    pages: Vec<(Page, String)>,
    open: Page,
    onopen: Callback<Page>,
    children: Element,
) -> Element {
    let windows = use_windows();
    let close = move |()| windows.close();
    if pages.len() < 2 {
        return rsx! {
            Dialog { title, on_phone: OnPhone::Full, onclose: close, {children} }
        };
    }
    rsx! {
        Dialog { title, width: Width::Wider, on_phone: OnPhone::Full, onclose: close,
            div { class: "flex flex-col desktop:flex-row gap-4 h-[min(520px,calc(70*var(--app-vh)))]",
                div { class: "w-full desktop:w-32 flex-shrink-0 self-start",
                    div { class: "glass-bubble rounded-lg p-1.5 flex gap-1 desktop:block desktop:space-y-0.5",
                        for (page , label) in pages {
                            button {
                                key: "{page:?}",
                                r#type: "button",
                                "aria-current": if page == open { "page" },
                                class: "w-full text-left px-2.5 py-1.5 touch:min-h-11 rounded text-sm transition-colors",
                                class: if page == open { "bg-interactive-selected text-txt-primary" } else { "text-txt-tertiary hover:text-txt-secondary hover:bg-interactive-hover" },
                                onclick: move |_| onopen.call(page),
                                {label}
                            }
                        }
                    }
                }
                for page in [open] {
                    PinArea { key: "{page:?}",
                        Scrolled { {children.clone()} }
                    }
                }
            }
        }
    }
}

#[component]
fn Scrolled(children: Element) -> Element {
    let is_covered = use_is_covered();
    rsx! {
        div {
            class: "h-full overflow-y-auto scrollbar-thin",
            class: if is_covered() { "pb-20" },
            {children}
        }
    }
}
