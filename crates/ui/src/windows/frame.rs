//! The large window with pages on the left, for the settings of everything.

use dioxus::prelude::*;

use crate::{
    layers::{Above, Kind},
    layout::use_layout,
    parts::{Drawn, Icon, shapes::CLOSE},
    texts::use_texts,
};

const ARROW: &str = "M20 11H7.83l5.59-5.59L12 4l-8 8 8 8 1.41-1.41L7.83 13H20v-2z";

/// A page.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Tab<T: 'static> {
    pub(crate) id: T,
    pub(crate) label: String,
    /// Its icon, made of lines.
    pub(crate) shape: Option<&'static str>,
    /// Whether something is waiting there.
    pub(crate) has_news: bool,
    /// Its parts, while it is open.
    pub(crate) below: Option<Element>,
}

impl<T> Tab<T> {
    pub(crate) const fn new(id: T, label: String) -> Self {
        Self {
            id,
            label,
            shape: None,
            has_news: false,
            below: None,
        }
    }
}

/// Pages that belong together, under their name.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Tabs<T: 'static> {
    pub(crate) title: String,
    pub(crate) tabs: Vec<Tab<T>>,
}

/// A window with as much room as there is, and a button to close it.
#[component]
pub(crate) fn LargeWindow(
    onclose: Callback<()>,
    /// What going back does instead of closing it.
    #[props(default)]
    onback: Option<Callback<()>>,
    children: Element,
) -> Element {
    let texts = use_texts();
    if use_layout().is_pocket() {
        return rsx! {
            Above { kind: Kind::Dialog, ondismiss: onback.unwrap_or(onclose),
                div {
                    role: "dialog",
                    "aria-modal": "true",
                    class: "fixed inset-0 z-[200] flex flex-col bg-surface-base animate-fade-in",
                    style: "bottom:var(--keyboard);padding-top:var(--safe-top);padding-bottom:var(--safe-bottom)",
                    div { class: "flex items-center justify-end px-4 pt-4 flex-shrink-0",
                        button {
                            r#type: "button",
                            class: "text-txt-tertiary hover:text-txt-primary transition-colors p-1 touch-hit",
                            "aria-label": texts.get("common:chrome.closeSettings"),
                            onclick: move |_| onclose.call(()),
                            Icon { shape: CLOSE }
                        }
                    }
                    div { class: "flex-1 min-h-0", {children} }
                }
            }
        };
    }
    rsx! {
        Above { kind: Kind::Dialog, ondismiss: onclose,
            div { class: "fixed inset-0 z-[200] flex items-center justify-center animate-fade-in",
                div {
                    class: "absolute inset-0 bg-black/50",
                    onclick: move |_| onclose.call(()),
                }
                div {
                    role: "dialog",
                    "aria-modal": "true",
                    class: "relative w-[90vw] max-w-6xl h-[85vh] flex flex-col glass-modal rounded-xl animate-slide-up overflow-hidden",
                    button {
                        r#type: "button",
                        class: "absolute top-4 right-4 z-10 p-1.5 touch-hit rounded-full bg-surface-elevated/50 backdrop-blur-sm text-txt-tertiary hover:text-txt-primary transition-colors",
                        "aria-label": texts.get("common:chrome.closeSettings"),
                        onclick: move |_| onclose.call(()),
                        Icon { shape: CLOSE, size: 20 }
                    }
                    {children}
                }
            }
        }
    }
}

/// The settings themselves. Their content is the page that is open, and begins at its top when
/// another one is.
#[component]
pub(crate) fn SettingsFrame<T: Copy + PartialEq + std::fmt::Debug + 'static>(
    /// Whose settings these are.
    card: Element,
    groups: Vec<Tabs<T>>,
    open: Signal<T>,
    /// Below the pages.
    #[props(default = rsx! {})]
    foot: Element,
    onclose: Callback<()>,
    children: Element,
) -> Element {
    let texts = use_texts();
    let is_pocket = use_layout().is_pocket();
    let mut open = open;
    let current = open();
    // A phone has room for the names of the pages or for one of them. Whoever wants another
    // one than the first has said so already.
    let first = groups.first().and_then(|group| group.tabs.first());
    let mut shows_page = use_signal(|| first.is_none_or(|tab| tab.id != current));
    let tab = move |tab: Tab<T>| {
        let is_open = tab.id == current;
        let color = if is_open {
            "bg-accent-primary/15 text-txt-primary font-medium"
        } else {
            "text-txt-secondary hover:text-txt-primary hover:bg-interactive-hover"
        };
        let icon = if is_open {
            "flex-shrink-0 text-accent-primary"
        } else {
            "flex-shrink-0 text-txt-tertiary"
        };
        rsx! {
            button {
                r#type: "button",
                class: "w-full min-w-0 text-left px-2.5 py-1.5 touch:min-h-11 rounded-lg text-sm transition-colors flex items-center gap-2.5 {color}",
                "aria-current": if is_open { "page" },
                onclick: move |_| {
                    open.set(tab.id);
                    shows_page.set(true);
                },
                if let Some(shape) = tab.shape {
                    Drawn { shape, size: 18, line: 1.6, class: icon }
                }
                span { class: "flex-1 min-w-0 truncate", {tab.label} }
                if tab.has_news {
                    span { class: "shrink-0 w-1.5 h-1.5 rounded-full bg-accent-amber" }
                }
            }
            if let Some(below) = tab.below.filter(|_| is_open) {
                {below}
            }
        }
    };
    let card = rsx! {
        div { class: "glass-bubble rounded-xl p-3 flex items-center gap-3 flex-shrink-0", {card} }
    };
    let names = rsx! {
        for (index , group) in groups.into_iter().enumerate() {
            div {
                class: "flex flex-col gap-0.5 flex-shrink-0",
                class: if index > 0 { "mt-3" },
                div { class: "text-[10px] font-semibold text-txt-tertiary uppercase tracking-wider px-2.5 pb-1",
                    {group.title}
                }
                for one in group.tabs {
                    {tab(one)}
                }
            }
        }
    };
    if is_pocket {
        let back = move |()| shows_page.set(false);
        return rsx! {
            LargeWindow { onclose, onback: shows_page().then(|| Callback::new(back)),
                if shows_page() {
                    div { class: "flex h-full",
                        for id in [current] {
                            Page { key: "{id:?}",
                                button {
                                    r#type: "button",
                                    class: "flex items-center gap-1.5 touch-hit text-txt-tertiary hover:text-txt-secondary mb-4 text-sm",
                                    "aria-label": texts.get("spaces:settings.backAria"),
                                    onclick: move |_| shows_page.set(false),
                                    Icon { shape: ARROW, size: 16 }
                                    {texts.get("spaces:settings.title")}
                                }
                                {children.clone()}
                            }
                        }
                    }
                } else {
                    div { class: "h-full overflow-y-auto p-4 space-y-3",
                        {card}
                        div { class: "glass-bubble rounded-xl p-2 flex flex-col", {names} }
                        {foot}
                    }
                }
            }
        };
    }
    rsx! {
        LargeWindow { onclose,
            div { class: "flex h-full",
                div { class: "flex w-64 flex-shrink-0 flex-col p-4 gap-3",
                    {card}
                    div { class: "glass-bubble rounded-xl px-2 py-3 flex-1 min-h-0 overflow-y-auto scrollbar-thin flex flex-col",
                        {names}
                    }
                    {foot}
                }
                for id in [current] {
                    Page { key: "{id:?}", {children.clone()} }
                }
            }
        }
    }
}

#[component]
fn Page(children: Element) -> Element {
    rsx! {
        PinArea {
            Scrolled { {children} }
        }
    }
}

/// Has a place at its bottom for what is [`Pinned`] in it. What scrolls is a part of it.
#[component]
pub(crate) fn PinArea(children: Element) -> Element {
    use_context_provider(Pins::new);
    rsx! {
        div { class: "flex-1 min-w-0 relative",
            {children}
            PinnedPlace {}
        }
    }
}

#[component]
fn Scrolled(children: Element) -> Element {
    let is_covered = use_is_covered();
    let room = if is_covered() { "pb-20" } else { "pb-6" };
    rsx! {
        div { class: "h-full overflow-y-auto scrollbar-thin pt-6 {room}",
            div { class: "px-6 max-w-[640px] mx-auto", {children} }
        }
    }
}

/// Whether something floats over the end of the page, which needs room below it then.
pub(crate) fn use_is_covered() -> Memo<bool> {
    let pins: Pins = use_context();
    use_memo(move || !pins.0.read().is_empty())
}

#[component]
fn PinnedPlace() -> Element {
    let pins: Pins = use_context();
    rsx! {
        div { class: "absolute bottom-0 inset-x-0 z-10 flex flex-col items-center pt-3 pb-4 pointer-events-none",
            for (id , pinned) in pins.0.read().clone() {
                div { key: "{id:?}", class: "pointer-events-auto", {pinned} }
            }
        }
    }
}

/// What stays at the bottom of a page, however far that is scrolled.
#[derive(Clone, Copy, PartialEq)]
struct Pins(Signal<Vec<(ScopeId, Element)>>);

impl Pins {
    fn new() -> Self {
        Self(Signal::new(Vec::new()))
    }
}

/// Stays at the bottom of the page of a [`SettingsFrame`] for as long as it is there itself.
/// Outside of one it is where it stands.
#[component]
pub(crate) fn Pinned(children: Element) -> Element {
    let pins = try_use_context::<Pins>();
    let id = use_hook(dioxus::core::current_scope_id);
    use_drop(move || {
        if let Some(mut pins) = pins {
            pins.0.write().retain(|(pinned, _)| *pinned != id);
        }
    });
    let Some(mut pins) = pins else {
        return children;
    };
    let mut pinned = pins.0.write();
    match pinned.iter_mut().find(|(other, _)| *other == id) {
        Some((_, content)) => *content = children,
        None => pinned.push((id, children)),
    }
    rsx! {}
}
