use dioxus::prelude::*;
use veyvox_protocol::ChangeAccount;

use super::{
    games::Games,
    page::{Page, Switch},
};
use crate::{
    account::{use_api, use_view},
    parts::{Group, use_toasts},
    texts::use_texts,
};

/// What can be on or off here.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Choice {
    /// Whether others find the account by its name.
    Discovery,
    /// Whether others see what it is doing.
    Activity,
}

impl Choice {
    fn change(self, is_on: bool) -> ChangeAccount {
        let mut change = ChangeAccount::default();
        match self {
            Self::Discovery => change.discoverable = Some(is_on),
            Self::Activity => change.show_activity = Some(is_on),
        }
        change
    }
}

/// Who finds this account, and what they see of it.
#[component]
pub(super) fn Privacy() -> Element {
    let texts = use_texts();
    let shown = use_view(|world| {
        let me = world.me();
        let shows_activity = me.own.is_some_and(|own| own.show_activity);
        (me.discoverable, shows_activity)
    });
    let Some((is_discoverable, shows_activity)) = shown else {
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
                    is_on: shows_activity,
                    choice: Choice::Activity,
                }
                if shows_activity {
                    Games {}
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
        Switch {
            label,
            hint,
            is_on: wanted().unwrap_or(is_on),
            is_off_limits: wanted().is_some(),
            onchange: move |is_on| {
                spawn(keep(is_on));
            },
        }
        if wanted().is_some() {
            div { class: "text-xs text-txt-tertiary mt-2", {texts.get("common:states.saving")} }
        }
    }
}
