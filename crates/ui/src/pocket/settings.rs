use dioxus::prelude::*;

use super::{
    Header, Step,
    instance::InstanceParts,
    row::{Row, Rows},
    use_pocket,
};
use crate::{
    host::use_host,
    layout::use_layout,
    texts::use_texts,
    transfers::TransfersButton,
    updates::use_updates,
    windows::{PinArea, SettingsPage, SettingsTab, use_is_covered, use_standing},
};

/// All pages of the settings, those that belong together in one box.
#[component]
pub(super) fn SettingsScreen() -> Element {
    let texts = use_texts();
    let pocket = use_pocket();
    let layout = use_layout();
    let updates = use_updates();
    let is_page = use_host().only_server().is_some();
    let standing = use_standing().unwrap_or_default();
    // Without keys of its own a phone records none, and a page hears them only while it is seen.
    let has_keys = !is_page && !layout.is_touched();
    let groups = SettingsTab::groups(standing);
    rsx! {
        Header { title: texts.get("common:labels.settings"), TransfersButton {} }
        div { class: "flex-1 min-h-0 overflow-y-auto pt-4 pb-8",
            for (title , tabs) in groups {
                Rows { key: "{title}", title: texts.get(title),
                    for tab in tabs.into_iter().filter(|tab| *tab != SettingsTab::Keybinds || has_keys) {
                        Row {
                            key: "{tab:?}",
                            shape: tab.shape(),
                            label: texts.get(tab.name()),
                            has_news: tab == SettingsTab::Instance && updates.has_news(),
                            onopen: move |()| pocket.open(Step::Setting(tab)),
                        }
                    }
                }
            }
        }
    }
}

/// One page of the settings.
#[component]
pub(super) fn SettingScreen(tab: SettingsTab) -> Element {
    let texts = use_texts();
    let standing = use_standing().unwrap_or_default();
    if tab == SettingsTab::Instance {
        return rsx! {
            if standing.is_admin {
                InstanceParts {}
            }
        };
    }
    rsx! {
        Header { title: texts.get(tab.name()), TransfersButton {} }
        if tab.is_there(standing) {
            Page { SettingsPage { tab } }
        }
    }
}

/// What is set on a screen, with a place at its lower edge for what stays there.
#[component]
pub(super) fn Page(children: Element) -> Element {
    rsx! {
        div { class: "flex-1 min-h-0 flex",
            PinArea {
                Scrolled { {children} }
            }
        }
    }
}

#[component]
fn Scrolled(children: Element) -> Element {
    let is_covered = use_is_covered();
    rsx! {
        div {
            class: "settings-page h-full overflow-y-auto p-4",
            class: if is_covered() { "pb-20" },
            {children}
        }
    }
}
