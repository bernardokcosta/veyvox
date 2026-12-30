//! A channel that has no overrides of its own follows its category.

use dioxus::prelude::*;
use veyvox_client::api::{Answer, Scope};
use veyvox_domain::permissions::override_set_version;

use super::Overrides;
use crate::{
    account::use_api,
    layers::{Confirm, Danger},
    parts::Icon,
    texts::use_texts,
    windows::space_parts::Rich,
};

const FOLLOW: &str = "M12 4V1L8 5l4 4V6c3.31 0 6 2.69 6 6 0 1.01-.25 1.97-.7 2.8l1.46 1.46C19.54 15.03 20 13.57 20 12c0-4.42-3.58-8-8-8zm0 14c-3.31 0-6-2.69-6-6 0-1.01.25-1.97.7-2.8L5.24 7.74C4.46 8.97 4 10.43 4 12c0 4.42 3.58 8 8 8v3l4-4-4-4v3z";

/// The category a channel is in.
#[derive(Clone, PartialEq)]
pub(crate) struct Followed {
    pub(crate) name: String,
    pub(crate) overrides: Overrides,
}

/// Says whether a channel follows its category, and lets it do so again.
#[component]
pub(crate) fn Follow(
    category: Followed,
    /// Those of the channel.
    overrides: Overrides,
    /// Something is not saved yet, and would be lost.
    is_blocked: bool,
    ondone: Callback<Answer<()>>,
) -> Element {
    let texts = use_texts();
    let api = use_api();
    let mut is_asking = use_signal(|| false);
    let mut is_busy = use_signal(|| false);
    // Before both are known, nothing can be said.
    let (Some(own), Some(others)) = (overrides.all(), category.overrides.all()) else {
        return rsx! {};
    };
    let follows = own.follows(&others);
    let theirs = category.overrides;
    let follow = move |()| {
        let version = override_set_version(&own);
        let api = api.peek().clone();
        let (Some(api), Some(Scope::Channel(channel))) = (api, overrides.scope()) else {
            return;
        };
        is_busy.set(true);
        spawn(async move {
            let answer = api.follow_category(channel, version).await;
            overrides.reload().await;
            theirs.reload().await;
            is_busy.set(false);
            is_asking.set(false);
            ondone.call(answer);
        });
    };
    let name = category.name;
    rsx! {
        div { class: "flex items-center gap-2 px-3 py-2 rounded-lg bg-tint/[0.03] text-[13px] text-txt-secondary",
            Icon {
                shape: FOLLOW,
                size: 14,
                class: if follows { "flex-shrink-0 text-accent-mint" } else { "flex-shrink-0 text-accent-amber" },
            }
            div { class: "flex-1 min-w-0",
                Rich {
                    pieces: texts.pieces(
                        if follows {
                            "spaces:permissions.categorySync.synced"
                        } else {
                            "spaces:permissions.categorySync.notSynced"
                        },
                        &[("name", &name)],
                    ),
                    strong: "font-semibold text-txt-primary",
                }
            }
            if !follows {
                button {
                    r#type: "button",
                    class: "flex-shrink-0 px-2.5 py-1 rounded-full text-xs font-medium text-txt-primary bg-tint/[0.06] hover:bg-tint/[0.1] transition-colors disabled:opacity-50 disabled:cursor-not-allowed touch:min-h-10",
                    disabled: is_blocked || is_busy(),
                    title: is_blocked.then(|| texts.get("spaces:permissions.categorySync.saveFirst")),
                    onclick: move |_| is_asking.set(true),
                    if is_busy() {
                        {texts.get("spaces:permissions.categorySync.syncing")}
                    } else {
                        {texts.get("spaces:permissions.categorySync.syncNow")}
                    }
                }
            }
        }
        if is_asking() {
            Confirm {
                title: texts.fill("spaces:permissions.categorySync.confirmTitle", &[("name", &name)]),
                label: texts.get("spaces:permissions.categorySync.confirm"),
                danger: Danger::Some,
                is_busy: is_busy(),
                onconfirm: follow,
                onclose: move |()| is_asking.set(false),
                Rich {
                    pieces: texts.pieces(
                        "spaces:permissions.categorySync.confirmDescription",
                        &[("name", &name)],
                    ),
                }
            }
        }
    }
}
