use dioxus::prelude::*;
use veyvox_protocol::ChangeAccount;

use super::{games::Games, page::Page};
use crate::{
    account::{use_api, use_view},
    parts::{Drawn, Group, SwitchRow, use_toasts},
    pocket::shapes,
    texts::use_texts,
};

/// What can be on or off here.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Choice {
    /// Whether others find the account by its name.
    Discovery,
    /// Whether others see what it is doing.
    Activity,
    /// Whether other players may be connected to it directly.
    Direct,
    /// Whether the server is told what goes wrong.
    Reports,
}

impl Choice {
    fn change(self, is_on: bool) -> ChangeAccount {
        let mut change = ChangeAccount::default();
        match self {
            Self::Discovery => change.discoverable = Some(is_on),
            Self::Activity => change.show_activity = Some(is_on),
            Self::Direct => change.direct_connections = Some(is_on),
            Self::Reports => change.error_reports = Some(is_on),
        }
        change
    }

    const fn shape(self) -> &'static str {
        match self {
            Self::Discovery => shapes::PEOPLE,
            Self::Activity => shapes::GAMES,
            Self::Direct => shapes::DIRECT,
            Self::Reports => shapes::FAILURES,
        }
    }
}

/// Who finds this account, what they see of it, and what its clients tell others.
#[component]
pub(super) fn Privacy() -> Element {
    let texts = use_texts();
    let shown = use_view(|world| {
        let me = world.me();
        (me.discoverable, me.own)
    });
    let Some((is_discoverable, Some(own))) = shown else {
        return rsx! {};
    };
    rsx! {
        Page { title: texts.get("settings:privacy.title"),
            Group { title: texts.get("settings:privacy.discovery.sectionTitle"),
                Kept {
                    label: texts.get("settings:privacy.discovery.label"),
                    hint: texts.get("settings:privacy.discovery.description"),
                    is_on: is_discoverable,
                    choice: Choice::Discovery,
                }
            }
            Group { title: texts.get("settings:privacy.activity.sectionTitle"),
                Kept {
                    label: texts.get("settings:privacy.activity.label"),
                    hint: texts.get("settings:privacy.activity.description"),
                    is_on: own.show_activity,
                    choice: Choice::Activity,
                }
                if own.show_activity {
                    Games {}
                }
            }
            Group { title: texts.get("settings:privacy.direct.sectionTitle"),
                Kept {
                    label: texts.get("settings:privacy.direct.label"),
                    hint: texts.get("settings:privacy.direct.description"),
                    is_on: own.direct_connections,
                    choice: Choice::Direct,
                }
            }
            Group { title: texts.get("settings:privacy.reports.sectionTitle"),
                Kept {
                    label: texts.get("settings:privacy.reports.label"),
                    hint: texts.get("settings:privacy.reports.description"),
                    is_on: own.error_reports,
                    choice: Choice::Reports,
                }
            }
        }
    }
}

/// A switch that the server keeps. It moves at once, and back if the server says no.
#[component]
fn Kept(label: String, hint: String, is_on: bool, choice: Choice) -> Element {
    let texts = use_texts();
    let toasts = use_toasts();
    let api = use_api();
    // What is being kept.
    let mut wanted = use_signal(|| None::<bool>);
    let keep = move |is_on: bool| async move {
        let Some(api) = api.peek().clone() else {
            return;
        };
        wanted.set(Some(is_on));
        if let Err(failure) = api.change_account(&choice.change(is_on)).await {
            toasts.warn(texts.failure(&failure));
        }
        wanted.set(None);
    };
    rsx! {
        div { class: "flex items-start gap-3",
            div { class: "w-9 h-9 rounded-lg bg-accent-primary/15 text-accent-primary flex items-center justify-center flex-shrink-0",
                Drawn { shape: choice.shape(), size: 18, line: 1.6 }
            }
            div { class: "flex-1 min-w-0",
                SwitchRow {
                    label,
                    hint,
                    is_on: wanted().unwrap_or(is_on),
                    is_off_limits: wanted().is_some(),
                    onchange: move |is_on| {
                        spawn(keep(is_on));
                    },
                }
            }
        }
        if wanted().is_some() {
            div { class: "text-xs text-txt-tertiary mt-2", {texts.get("common:states.saving")} }
        }
    }
}
