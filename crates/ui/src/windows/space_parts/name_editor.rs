use dioxus::prelude::*;
use veyvox_client::api::Answer;

use super::{Field, RENAME, SAVE};
use crate::{parts::Icon, texts::use_texts};

/// What came of saving something. Whoever asked waits for it.
pub(crate) type Reply = Callback<Answer<()>>;

/// A name that becomes a field when it is pressed. Escape ends only that.
#[component]
pub(crate) fn NameEditor(
    name: String,
    icon: &'static str,
    can_edit: bool,
    /// What the button does.
    action: String,
    /// What the field is for.
    label: String,
    most: usize,
    /// As the server keeps a name. One that is the same or nothing is not sent.
    normal: Callback<String, String>,
    /// Saves it, and says what came of it. After a failure the field stays as it is.
    onsave: Callback<(String, Reply)>,
) -> Element {
    let texts = use_texts();
    let mut draft = use_signal(|| None::<String>);
    let mut is_busy = use_signal(|| false);
    let close = use_callback(move |()| {
        if !is_busy() {
            draft.set(None);
        }
    });
    let current = name.clone();
    let save = use_callback(move |()| {
        let written = draft.peek().clone().unwrap_or_default();
        if is_busy() {
            return;
        }
        let next = normal.call(written.clone());
        if next.is_empty() || next == current {
            return close.call(());
        }
        is_busy.set(true);
        let done = Callback::new(move |answer: Answer<()>| {
            is_busy.set(false);
            if answer.is_ok() {
                draft.set(None);
            }
        });
        onsave.call((written.trim().to_owned(), done));
    });
    rsx! {
        div { class: "flex items-center gap-2 text-txt-primary",
            Icon { shape: icon, size: 20, class: "opacity-60 flex-shrink-0" }
            if !can_edit {
                span { class: "min-w-0 truncate text-sm font-medium", {name} }
            } else if let Some(written) = draft() {
                div { class: "flex min-w-0 flex-1 items-center gap-2",
                    Field {
                        text: written,
                        name: label,
                        most,
                        class: "input-standard min-w-0 flex-1 py-1.5 px-2 text-sm",
                        is_first: true,
                        is_off: is_busy(),
                        onchange: move |text| draft.set(Some(text)),
                        onenter: save,
                        onescape: close,
                    }
                    button {
                        r#type: "button",
                        class: "{SAVE}",
                        disabled: is_busy(),
                        onclick: move |_| save.call(()),
                        if is_busy() {
                            {texts.get("common:states.saving")}
                        } else {
                            {texts.get("common:actions.save")}
                        }
                    }
                    button {
                        r#type: "button",
                        class: "flex-shrink-0 px-2 py-1.5 text-sm text-txt-tertiary hover:text-txt-secondary transition-colors disabled:opacity-50 touch:min-h-10",
                        disabled: is_busy(),
                        onclick: move |_| close.call(()),
                        {texts.get("common:actions.cancel")}
                    }
                }
            } else {
                button {
                    r#type: "button",
                    class: "group -mx-1 flex min-w-0 items-center gap-1.5 rounded px-1 text-left text-sm font-medium transition-colors hover:bg-interactive-hover",
                    title: action,
                    onclick: move |_| draft.set(Some(name.clone())),
                    span { class: "min-w-0 truncate", {name.clone()} }
                    Icon {
                        shape: RENAME,
                        size: 14,
                        class: "flex-shrink-0 text-txt-tertiary opacity-70 transition-opacity group-hover:opacity-100",
                    }
                }
            }
        }
    }
}
