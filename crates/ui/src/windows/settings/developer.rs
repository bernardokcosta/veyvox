use dioxus::prelude::*;
use veyvox_protocol::ChangeAccount;

use super::page::{Page, Switch};
use crate::{
    account::{use_api, use_view},
    parts::use_toasts,
    texts::use_texts,
};

/// For who writes programs. It belongs to the account, so the switch only moves once the
/// server knows it, on every device.
#[component]
pub(super) fn Developer() -> Element {
    let texts = use_texts();
    let toasts = use_toasts();
    let api = use_api();
    let mut is_busy = use_signal(|| false);
    let is_on = use_view(|world| world.me().own.is_some_and(|own| own.developer_mode));
    let change = move |is_on: bool| async move {
        let Some(api) = api.peek().clone() else {
            return;
        };
        is_busy.set(true);
        let change = ChangeAccount {
            developer_mode: Some(is_on),
            ..ChangeAccount::default()
        };
        if let Err(failure) = api.change_account(&change).await {
            tracing::warn!(%failure, "the server did not keep it");
            toasts.warn(texts.get("settings:developer.mode.saveFailed"));
        }
        is_busy.set(false);
    };
    rsx! {
        Page { title: texts.get("settings:developer.title"),
            div { class: "rounded-lg bg-tint/[0.03] border border-tint/[0.04] p-3.5",
                Switch {
                    label: texts.get("settings:developer.mode.label"),
                    hint: texts.get("settings:developer.mode.description"),
                    is_on: is_on.unwrap_or_default(),
                    is_off_limits: is_busy(),
                    onchange: move |is_on| {
                        spawn(change(is_on));
                    },
                }
            }
        }
    }
}
