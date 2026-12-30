//! Who can sign up and make spaces, and the invites for everybody else.

mod expiry;
mod filter;
mod form;
mod invites;
mod redemptions;
mod row;

use dioxus::prelude::*;
use veyvox_client::api::Failure;
use veyvox_protocol::admin::{ChangeInstance, InstanceSettings};

use self::invites::Invites;
use super::{
    decided::{Decided, Undecided},
    parts::{BOX, Label, Wrong},
};
use crate::{
    parts::{SaveBar, Toggle, Tone, use_toasts},
    texts::use_texts,
};

/// What was switched and not saved. `None` is untouched, so what somebody else decides
/// meanwhile appears.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Draft {
    registration: Option<bool>,
    space_creation: Option<bool>,
}

impl Draft {
    fn is_changed(self, settings: &InstanceSettings) -> bool {
        self.registration
            .is_some_and(|is_open| is_open != settings.registration_open)
            || self
                .space_creation
                .is_some_and(|is_open| is_open != settings.space_creation_open)
    }
}

#[component]
pub(super) fn Registration(decided: Decided) -> Element {
    let texts = use_texts();
    let toasts = use_toasts();
    let mut draft = use_signal(Draft::default);
    let mut is_busy = use_signal(|| false);
    let mut failure = use_signal(|| None::<Failure>);
    let Some(settings) = decided.get() else {
        return rsx! {
            Undecided { decided }
        };
    };
    let save = move |()| {
        let Draft {
            registration,
            space_creation,
        } = draft();
        let change = ChangeInstance {
            registration_open: registration,
            space_creation_open: space_creation,
            ..ChangeInstance::default()
        };
        is_busy.set(true);
        failure.set(None);
        spawn(async move {
            match decided.change(change).await {
                Ok(_) => {
                    draft.set(Draft::default());
                    toasts.show(Tone::Success, texts.get("admin:registration.saved"));
                }
                Err(why) => {
                    failure.set(Some(why));
                    toasts.warn(texts.get("admin:registration.saveFailed"));
                }
            }
            is_busy.set(false);
        });
    };
    let now = draft();
    rsx! {
        div { class: "space-y-5",
            h2 { class: "text-lg font-semibold text-txt-primary", {texts.get("admin:registration.title")} }
            Switch {
                part: "public",
                is_on: now.registration.unwrap_or(settings.registration_open),
                onchange: move |is_open| draft.write().registration = Some(is_open),
            }
            Switch {
                part: "spaceCreation",
                is_on: now.space_creation.unwrap_or(settings.space_creation_open),
                onchange: move |is_open| draft.write().space_creation = Some(is_open),
            }
            Invites {}
            if let Some(failure) = failure() {
                Wrong { text: texts.failure(&failure) }
            }
            if now.is_changed(&settings) {
                SaveBar {
                    is_busy: is_busy(),
                    onsave: save,
                    onreset: move |()| {
                        draft.set(Draft::default());
                        failure.set(None);
                    },
                }
            }
        }
    }
}

#[component]
fn Switch(part: &'static str, is_on: bool, onchange: Callback<bool>) -> Element {
    let texts = use_texts();
    let text = |what: &str| texts.get(&format!("admin:registration.{part}.{what}"));
    let name = text("toggleLabel");
    rsx! {
        div {
            Label { text: text("label") }
            div { class: "{BOX} flex items-center justify-between gap-4",
                div { class: "flex-1",
                    div { class: "text-sm font-medium text-txt-primary", {name.clone()} }
                    div { class: "text-xs text-txt-tertiary mt-0.5", {text("toggleDescription")} }
                }
                Toggle { is_on, name, onchange }
            }
        }
    }
}
