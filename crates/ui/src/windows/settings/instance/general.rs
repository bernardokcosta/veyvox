use dioxus::prelude::*;
use veyvox_client::api::Failure;
use veyvox_protocol::{Patch, admin::ChangeInstance};

use super::{
    decided::{Decided, Undecided},
    parts::{BOX, Heading, Label, Line, Wrong, length},
};
use crate::{
    account::use_api,
    parts::{SaveBar, Tone, use_toasts},
    pick::GifSearch,
    texts::use_texts,
};

const NAME_MAX: usize = 32;

/// What was typed. `None` is untouched, so what somebody else decides meanwhile appears.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Draft {
    name: Option<String>,
    klipy: Option<String>,
    giphy: Option<String>,
}

impl Draft {
    fn is_changed(&self, name: &str) -> bool {
        self.klipy.is_some()
            || self.giphy.is_some()
            || self.name.as_deref().is_some_and(|typed| typed != name)
    }

    /// An empty key takes the one away that is there.
    fn change(self) -> ChangeInstance {
        let key = |typed: Option<String>| typed.map_or(Patch::Keep, Patch::Set);
        ChangeInstance {
            instance_name: self.name,
            gif_api_key: key(self.klipy),
            giphy_api_key: key(self.giphy),
            ..ChangeInstance::default()
        }
    }
}

#[component]
pub(super) fn General(decided: Decided) -> Element {
    let texts = use_texts();
    let toasts = use_toasts();
    let api = use_api();
    let gifs: GifSearch = use_context();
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
                    if let Some(api) = api.peek().clone() {
                        gifs.load(api).await;
                    }
                }
                Err(why) => failure.set(Some(why)),
            }
            is_busy.set(false);
        });
    };
    let name = draft
        .read()
        .name
        .clone()
        .unwrap_or_else(|| settings.instance_name.clone());
    let label = texts.get("admin:general.instanceName.label");
    rsx! {
        div { class: "space-y-5",
            Heading {
                title: texts.get("admin:general.title"),
                hint: texts.get("admin:general.description"),
            }
            div {
                Label { text: label.clone() }
                div { class: BOX,
                    Line {
                        value: name.clone(),
                        name: label,
                        placeholder: texts.get("common:appName"),
                        most: NAME_MAX,
                        onchange: move |typed| draft.write().name = Some(typed),
                    }
                    div { class: "text-[11px] text-txt-tertiary text-right mt-1",
                        {
                            texts.fill(
                                "admin:general.instanceName.counter",
                                &[("length", &length(&name)), ("max", &NAME_MAX)],
                            )
                        }
                    }
                }
            }
            div {
                Label { text: texts.get("admin:general.gif.label") }
                div { class: "space-y-2",
                    Key {
                        service: "Klipy",
                        hint: texts.get("admin:general.gif.description"),
                        placeholder: texts.get("admin:general.gif.placeholderKey"),
                        is_saved: settings.gif_enabled,
                        typed: draft.read().klipy.clone(),
                        onchange: move |typed| draft.write().klipy = Some(typed),
                    }
                    Key {
                        service: "GIPHY",
                        hint: texts.get("admin:general.gif.giphyDescription"),
                        placeholder: texts.get("admin:general.gif.giphyPlaceholderKey"),
                        is_saved: settings.giphy_enabled,
                        typed: draft.read().giphy.clone(),
                        onchange: move |typed| draft.write().giphy = Some(typed),
                    }
                }
            }
            if let Some(failure) = failure() {
                Wrong { text: texts.failure(&failure) }
            }
            if draft.read().is_changed(&settings.instance_name) {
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

/// The key for a service that finds moving pictures. The one that is saved is never shown.
#[component]
fn Key(
    service: &'static str,
    hint: String,
    placeholder: String,
    is_saved: bool,
    #[props(!optional)] typed: Option<String>,
    onchange: Callback<String>,
) -> Element {
    let texts = use_texts();
    let is_untouched = typed.is_none();
    rsx! {
        div { class: "{BOX} space-y-2",
            div { class: "text-sm font-medium text-txt-primary", {service} }
            p { class: "text-xs text-txt-tertiary", {hint} }
            Line {
                value: typed.unwrap_or_default(),
                name: placeholder.clone(),
                placeholder: if is_saved { texts.get("admin:general.gif.placeholderSaved") } else { placeholder },
                is_secret: true,
                onchange,
            }
            div { class: "flex items-center gap-2",
                span {
                    class: "inline-flex items-center gap-1 text-[11px] font-medium px-1.5 py-0.5 rounded",
                    class: if is_saved { "bg-status-online/15 text-status-online" } else { "bg-tint/5 text-txt-tertiary" },
                    {
                        texts.get(
                            if is_saved {
                                "admin:general.gif.enabled"
                            } else {
                                "admin:general.gif.notConfigured"
                            },
                        )
                    }
                }
                if is_saved && is_untouched {
                    button {
                        r#type: "button",
                        class: "text-[11px] text-txt-tertiary hover:text-txt-danger transition-colors",
                        onclick: move |_| onchange.call(String::new()),
                        {texts.get("admin:general.gif.clearKey")}
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_is_only_sent_when_somebody_touched_it() {
        let change = Draft {
            name: Some("Garden".to_owned()),
            klipy: Some(String::new()),
            giphy: None,
        }
        .change();

        assert_eq!(change.instance_name.as_deref(), Some("Garden"));
        assert_eq!(change.gif_api_key, Patch::Set(String::new()));
        assert_eq!(change.giphy_api_key, Patch::Keep);
    }

    #[test]
    fn typing_the_same_name_again_changes_nothing() {
        let draft = |name: Option<&str>| Draft {
            name: name.map(str::to_owned),
            ..Draft::default()
        };

        assert!(!draft(None).is_changed("Garden"));
        assert!(!draft(Some("Garden")).is_changed("Garden"));
        assert!(draft(Some("Yard")).is_changed("Garden"));
        assert!(
            Draft {
                klipy: Some(String::new()),
                ..Draft::default()
            }
            .is_changed("Garden")
        );
    }
}
