//! The server, for its admins.

mod decided;
mod failures;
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
    Failures,
    Updates,
}

impl Section {
    pub(crate) const ALL: [Self; 9] = [
        Self::General,
        Self::Registration,
        Self::Streaming,
        Self::Storage,
        Self::Users,
        Self::Games,
        Self::Terms,
        Self::Failures,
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
            Self::Failures => "settings:instance.tabs.failures",
            Self::Updates => "settings:instance.tabs.updates",
        }
    }
}

/// The parts of the page, below its name in the navigation.
#[component]
pub(super) fn Sections(open: Section, onopen: Callback<Section>) -> Element {
    let texts = use_texts();
    let updates = use_updates();
    rsx! {
        div { class: "ml-[18px] pl-2 my-1 border-l border-tint/[0.1] flex flex-col gap-0.5 flex-shrink-0",
            for section in Section::ALL {
                button {
                    key: "{section:?}",
                    r#type: "button",
                    "aria-current": if open == section { "true" },
                    class: "w-full flex items-center gap-1.5 text-left px-2.5 py-1.5 text-[13px] rounded-lg transition-colors touch:min-h-10",
                    class: if open == section { "bg-interactive-hover text-txt-primary font-medium" } else { "text-txt-tertiary hover:text-txt-primary hover:bg-interactive-hover" },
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
        Section::Failures => rsx! {
            failures::Failures {}
        },
        Section::Updates => rsx! {
            updates::Updates {}
        },
    }
}
