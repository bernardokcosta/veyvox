use dioxus::prelude::*;

use super::{Header, Step, instance::InstanceParts, row::Row, shapes, use_pocket};
use crate::{
    host::use_host,
    layout::use_layout,
    texts::use_texts,
    transfers::TransfersButton,
    updates::use_updates,
    windows::{PinArea, SettingsPage, SettingsTab, use_is_covered, use_standing},
};

const fn shape(tab: SettingsTab) -> &'static str {
    match tab {
        SettingsTab::Account => shapes::ACCOUNT,
        SettingsTab::Appearance => shapes::APPEARANCE,
        SettingsTab::Voice => shapes::VOICE,
        SettingsTab::Notifications => shapes::NOTIFICATIONS,
        SettingsTab::Privacy => shapes::PRIVACY,
        SettingsTab::Stickers => shapes::STICKERS,
        SettingsTab::Keybinds => shapes::KEYBINDS,
        SettingsTab::Desktop => shapes::DESKTOP,
        SettingsTab::Android => shapes::ANDROID,
        SettingsTab::Developer => shapes::DEVELOPER,
        SettingsTab::Bots => shapes::BOTS,
        SettingsTab::Terms => shapes::TERMS,
        SettingsTab::Instance => shapes::INSTANCE,
    }
}

/// All pages of the settings, one below the other.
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
    let tabs = [
        &SettingsTab::OF_USER[..],
        &SettingsTab::OF_APP,
        &[SettingsTab::Instance],
    ];
    let tabs = tabs
        .concat()
        .into_iter()
        .filter(move |tab| tab.is_there(standing) && (*tab != SettingsTab::Keybinds || has_keys));
    rsx! {
        Header { title: texts.get("common:labels.settings"), TransfersButton {} }
        div { class: "flex-1 min-h-0 overflow-y-auto",
            for tab in tabs {
                Row {
                    key: "{tab:?}",
                    shape: shape(tab),
                    label: texts.get(tab.name()),
                    has_news: tab == SettingsTab::Instance && updates.has_news(),
                    onopen: move |()| pocket.open(Step::Setting(tab)),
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
            class: "h-full overflow-y-auto p-4",
            class: if is_covered() { "pb-20" },
            {children}
        }
    }
}
