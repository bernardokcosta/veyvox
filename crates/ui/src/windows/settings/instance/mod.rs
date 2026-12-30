//! The server, for its admins.

mod decided;
mod games;
mod general;
mod parts;
mod registration;
mod storage;
mod streaming;
mod terms;
mod updates;
mod users;

use dioxus::prelude::*;

use self::decided::use_decided;
use crate::{texts::use_texts, updates::use_updates};

/// The parts of the page, in their order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum Section {
    #[default]
    General,
    Registration,
    Streaming,
    Storage,
    Users,
    Games,
    Terms,
    Updates,
}

impl Section {
    pub(crate) const ALL: [Self; 8] = [
        Self::General,
        Self::Registration,
        Self::Streaming,
        Self::Storage,
        Self::Users,
        Self::Games,
        Self::Terms,
        Self::Updates,
    ];

    const fn name(self) -> &'static str {
        match self {
            Self::General => "settings:instance.tabs.general",
            Self::Registration => "settings:instance.tabs.registration",
            Self::Streaming => "settings:instance.tabs.streaming",
            Self::Storage => "settings:instance.tabs.storage",
            Self::Users => "settings:instance.tabs.users",
            Self::Games => "settings:instance.tabs.games",
            Self::Terms => "settings:instance.tabs.terms",
            Self::Updates => "settings:instance.tabs.updates",
        }
    }
}

/// The parts of the page once more, below its name in the navigation.
#[component]
pub(super) fn Sections(open: Section, onopen: Callback<Section>) -> Element {
    let texts = use_texts();
    let updates = use_updates();
    rsx! {
        div { class: "overflow-hidden flex-shrink-0",
            for section in Section::ALL {
                button {
                    key: "{section:?}",
                    r#type: "button",
                    class: "w-full flex items-center gap-1.5 text-left pl-6 pr-2 py-1 text-xs rounded-md transition-colors touch:min-h-10",
                    class: if open == section { "text-txt-primary" } else { "text-txt-tertiary hover:text-txt-secondary" },
                    onclick: move |_| onopen.call(section),
                    span { class: "truncate", {texts.get(section.name())} }
                    if section == Section::Updates && updates.has_news() {
                        span { class: "shrink-0 w-1.5 h-1.5 rounded-full bg-accent-amber" }
                    }
                }
            }
        }
    }
}

#[component]
fn Tabs(open: Section, onopen: Callback<Section>) -> Element {
    let texts = use_texts();
    let updates = use_updates();
    rsx! {
        div {
            role: "tablist",
            class: "flex gap-4 border-b border-tint/[0.06] -mt-2 mb-4",
            for section in Section::ALL {
                button {
                    key: "{section:?}",
                    r#type: "button",
                    role: "tab",
                    "aria-selected": "{open == section}",
                    class: "pb-2.5 text-sm transition-colors relative touch:min-h-10",
                    class: if open == section { "text-txt-primary font-medium" } else { "text-txt-tertiary hover:text-txt-secondary" },
                    onclick: move |_| onopen.call(section),
                    {texts.get(section.name())}
                    if section == Section::Updates && updates.has_news() {
                        span { class: "ml-1.5 inline-block w-1.5 h-1.5 rounded-full bg-accent-amber align-middle" }
                    }
                    if open == section {
                        span { class: "absolute bottom-0 left-0 right-0 h-0.5 bg-accent-primary rounded-full" }
                    }
                }
            }
        }
    }
}

#[component]
pub(super) fn Instance(open: Section, onopen: Callback<Section>) -> Element {
    rsx! {
        div { class: "space-y-4",
            Tabs { open, onopen }
            Part { open }
        }
    }
}

/// One part of the page.
#[component]
pub(crate) fn Part(open: Section) -> Element {
    let decided = use_decided();
    match open {
        Section::General => rsx! {
            general::General { decided }
        },
        Section::Registration => rsx! {
            registration::Registration { decided }
        },
        Section::Streaming => rsx! {
            streaming::Streaming {}
        },
        Section::Storage => rsx! {
            storage::Storage { decided }
        },
        Section::Users => rsx! {
            users::Users {}
        },
        Section::Games => rsx! {
            games::Games {}
        },
        Section::Terms => rsx! {
            terms::TermsOfServer { decided }
        },
        Section::Updates => rsx! {
            updates::Updates {}
        },
    }
}
