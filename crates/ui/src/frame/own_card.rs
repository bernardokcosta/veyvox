//! The own profile next to the own area, with the status to choose.

use dioxus::prelude::*;
use veyvox_protocol::{ChangeAccount, Status};

use crate::{
    account::{use_api, use_view},
    layers::{At, Handle, Side},
    parts::{Icon, status_class, status_text, use_toasts},
    people::Card,
    texts::use_texts,
};

const CHEVRON: &str = "M10 6L8.59 7.41 13.17 12l-4.58 4.59L10 18l6-6z";
const TICK: &str = "M9 16.17L4.83 12l-1.42 1.41L9 19 21 7l-1.41-1.41z";
/// Those that can be chosen.
const CHOICES: [Status; 3] = [Status::Online, Status::Idle, Status::Dnd];

#[component]
pub(super) fn OwnCard(at: Handle, onclose: Callback<()>) -> Element {
    let Some((user, status)) = use_view(|world| (world.me().id, world.me().status)) else {
        return rsx! {};
    };
    rsx! {
        Card { user, space: None, at: At::Element(at), side: Side::Right, onclose, StatusPicker { status } }
    }
}

/// The status, which unfolds into those that can be chosen.
#[component]
fn StatusPicker(status: Status) -> Element {
    let texts = use_texts();
    let toasts = use_toasts();
    let api = use_api();
    let mut is_open = use_signal(|| false);
    let mut is_saving = use_signal(|| false);
    let choose = move |chosen: Status| async move {
        if is_saving() {
            return;
        }
        if chosen == status {
            is_open.set(false);
            return;
        }
        let Some(api) = api.peek().clone() else {
            return;
        };
        is_saving.set(true);
        let change = ChangeAccount {
            status: Some(chosen),
            ..ChangeAccount::default()
        };
        match api.change_account(&change).await {
            Ok(_) => is_open.set(false),
            Err(failure) => {
                let reason = texts.failure(&failure);
                toasts
                    .warn(texts.fill("social:profile.status.changeFailed", &[("reason", &reason)]));
            }
        }
        is_saving.set(false);
    };
    let dot = |status: Status| {
        rsx! {
            span { class: "w-2.5 h-2.5 rounded-full flex-shrink-0 {status_class(status)}" }
        }
    };
    let turned = if is_open() { "rotate-90" } else { "" };
    rsx! {
        div { class: "-mx-2",
            button {
                r#type: "button",
                "aria-expanded": "{is_open}",
                title: texts.get("social:profile.status.change"),
                class: "w-full flex items-center gap-2.5 px-2 py-1.5 rounded-md text-left hover:bg-tint/[0.05] transition-colors touch:min-h-10",
                onclick: move |_| is_open.toggle(),
                {dot(status)}
                span { class: "flex-1 min-w-0 text-[13px] text-txt-primary truncate",
                    {texts.get(status_text(status))}
                }
                Icon {
                    shape: CHEVRON,
                    size: 16,
                    class: "text-txt-tertiary flex-shrink-0 transition-transform {turned}",
                }
            }
            if is_open() {
                div {
                    role: "menu",
                    "aria-label": texts.get("social:profile.status.change"),
                    class: "mt-1 space-y-0.5",
                    for choice in CHOICES {
                        button {
                            key: "{status_text(choice)}",
                            r#type: "button",
                            role: "menuitemradio",
                            "aria-checked": "{choice == status}",
                            disabled: is_saving(),
                            class: "w-full flex items-center gap-2.5 pl-6 pr-2 py-1.5 rounded-md text-left transition-colors disabled:opacity-60 disabled:cursor-wait",
                            class: if choice == status { "bg-tint/[0.06] text-txt-primary" } else { "hover:bg-tint/[0.05] text-txt-secondary" },
                            onclick: move |_| choose(choice),
                            {dot(choice)}
                            span { class: "flex-1 min-w-0 text-[13px] truncate", {texts.get(status_text(choice))} }
                            if choice == status {
                                Icon { shape: TICK, size: 14, class: "text-accent-primary flex-shrink-0" }
                            }
                        }
                    }
                }
            }
        }
    }
}
