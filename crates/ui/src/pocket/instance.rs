use dioxus::prelude::*;

use super::{
    Header, Step,
    row::{Row, Rows},
    settings::Page,
    shapes, use_pocket,
};
use crate::{
    account::use_view,
    texts::use_texts,
    transfers::TransfersButton,
    updates::use_updates,
    windows::{InstancePart, InstanceSection},
};

/// The parts, in their order on a phone.
const ORDER: [InstanceSection; 9] = [
    InstanceSection::General,
    InstanceSection::Registration,
    InstanceSection::Streaming,
    InstanceSection::Storage,
    InstanceSection::Games,
    InstanceSection::Terms,
    InstanceSection::Failures,
    InstanceSection::Updates,
    InstanceSection::Users,
];

const fn look(section: InstanceSection) -> (&'static str, &'static str) {
    match section {
        InstanceSection::General => ("admin:mobile.sections.general", shapes::GENERAL),
        InstanceSection::Registration => {
            ("admin:mobile.sections.registration", shapes::REGISTRATION)
        }
        InstanceSection::Streaming => ("admin:mobile.sections.streaming", shapes::STREAMING),
        InstanceSection::Storage => ("admin:mobile.sections.storage", shapes::STORAGE),
        InstanceSection::Games => ("admin:mobile.sections.games", shapes::GAMES),
        InstanceSection::Terms => ("settings:instance.tabs.terms", shapes::TERMS),
        InstanceSection::Failures => ("settings:instance.tabs.failures", shapes::FAILURES),
        InstanceSection::Updates => ("admin:mobile.sections.updates", shapes::UPDATES),
        InstanceSection::Users => ("admin:mobile.sections.users", shapes::USERS),
    }
}

/// What an admin can set for the server, one part below the other.
#[component]
pub(super) fn InstanceParts() -> Element {
    let texts = use_texts();
    let pocket = use_pocket();
    let updates = use_updates();
    rsx! {
        Header { title: texts.get("admin:mobile.title"), TransfersButton {} }
        div { class: "flex-1 min-h-0 overflow-y-auto pt-4 pb-8",
            Rows {
                for section in ORDER {
                    Row {
                        key: "{section:?}",
                        shape: look(section).1,
                        label: texts.get(look(section).0),
                        has_news: section == InstanceSection::Updates && updates.has_news(),
                        onopen: move |()| pocket.open(Step::Instance(section)),
                    }
                }
            }
        }
    }
}

/// One part of it.
#[component]
pub(super) fn InstanceScreen(section: InstanceSection) -> Element {
    let texts = use_texts();
    let is_admin = use_view(|world| world.me().is_admin).unwrap_or_default();
    let (name, _) = look(section);
    rsx! {
        Header { title: texts.get(name), TransfersButton {} }
        if is_admin {
            Page { InstancePart { open: section } }
        }
    }
}
