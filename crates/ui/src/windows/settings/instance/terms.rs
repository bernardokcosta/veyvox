use dioxus::prelude::*;
use veyvox_client::api::Failure;
use veyvox_protocol::{
    Patch,
    admin::{ChangeInstance, InstanceSettings},
};

use super::{
    decided::{Decided, Undecided},
    parts::{BOX, Heading, Label, Wrong},
};
use crate::{
    parts::{SaveBar, TextField, Tone, use_toasts},
    texts::use_texts,
};

/// As long as the server takes them.
const TERMS_MAX: usize = 100_000;

/// What was typed. `None` is untouched, so what somebody else decides meanwhile appears.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Draft {
    terms_of_use: Option<String>,
    privacy_policy: Option<String>,
}

impl Draft {
    fn is_changed(&self, settings: &InstanceSettings) -> bool {
        let is_other = |typed: &Option<String>, saved: &Option<String>| {
            typed
                .as_ref()
                .is_some_and(|typed| typed.trim() != saved.as_deref().unwrap_or_default())
        };
        is_other(&self.terms_of_use, &settings.terms_of_use)
            || is_other(&self.privacy_policy, &settings.privacy_policy)
    }

    fn change(self) -> ChangeInstance {
        let text = |typed: Option<String>| typed.map_or(Patch::Keep, Patch::Set);
        ChangeInstance {
            terms_of_use: text(self.terms_of_use),
            privacy_policy: text(self.privacy_policy),
            ..ChangeInstance::default()
        }
    }
}

/// What the server asks of people besides the terms of Veyvox.
#[component]
pub(super) fn TermsOfServer(decided: Decided) -> Element {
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
        let change = draft.peek().clone().change();
        is_busy.set(true);
        failure.set(None);
        spawn(async move {
            match decided.change(change).await {
                Ok(_) => {
                    draft.set(Draft::default());
                    toasts.show(Tone::Success, texts.get("common:states.settingsSaved"));
                }
                Err(why) => failure.set(Some(why)),
            }
            is_busy.set(false);
        });
    };
    let shown = |typed: &Option<String>, saved: &Option<String>| {
        typed.clone().or_else(|| saved.clone()).unwrap_or_default()
    };
    let terms_of_use = shown(&draft.read().terms_of_use, &settings.terms_of_use);
    let privacy_policy = shown(&draft.read().privacy_policy, &settings.privacy_policy);
    rsx! {
        div { class: "space-y-5",
            Heading {
                title: texts.get("admin:terms.title"),
                hint: texts.get("admin:terms.description"),
            }
            LongText {
                name: texts.get("admin:terms.termsOfUse"),
                text: terms_of_use,
                onchange: move |typed| draft.write().terms_of_use = Some(typed),
            }
            LongText {
                name: texts.get("admin:terms.privacyPolicy"),
                text: privacy_policy,
                onchange: move |typed| draft.write().privacy_policy = Some(typed),
            }
            div { class: "text-xs text-txt-tertiary", {texts.get("admin:terms.askedAgain")} }
            if let Some(failure) = failure() {
                Wrong { text: texts.failure(&failure) }
            }
            if draft.read().is_changed(&settings) {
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
fn LongText(name: String, text: String, onchange: Callback<String>) -> Element {
    let texts = use_texts();
    rsx! {
        div {
            Label { text: name.clone() }
            div { class: BOX,
                TextField {
                    text,
                    most: TERMS_MAX,
                    name,
                    placeholder: texts.get("admin:terms.placeholder"),
                    rows: 10,
                    onchange,
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_text_that_somebody_touched_is_sent() {
        let change = Draft {
            terms_of_use: Some("Be kind.".to_owned()),
            privacy_policy: None,
        }
        .change();

        assert_eq!(change.terms_of_use, Patch::Set("Be kind.".to_owned()));
        assert_eq!(change.privacy_policy, Patch::Keep);
    }
}
