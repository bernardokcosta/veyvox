use dioxus::prelude::*;
use veyvox_domain::ids::SpaceId;

use super::NAME_MOST;
use crate::{
    account::use_api,
    texts::use_texts,
    windows::{
        space_parts::{Failed, Field, Pane, SmallTitle},
        use_windows,
    },
};

/// Makes a category.
#[component]
pub(super) fn CreateCategory(space: SpaceId, is_shown: bool) -> Element {
    let texts = use_texts();
    let windows = use_windows();
    let api = use_api();
    let mut name = use_signal(String::new);
    let mut problem = use_signal(|| None::<String>);
    let mut is_busy = use_signal(|| false);
    let submit = use_callback(move |()| {
        let Some(api) = api.peek().clone().filter(|_| !is_busy()) else {
            return;
        };
        let written = name.peek().trim().to_owned();
        if written.is_empty() {
            problem.set(Some(texts.get("spaces:category.create.nameRequired")));
            return;
        }
        problem.set(None);
        is_busy.set(true);
        spawn(async move {
            match api.create_category(space, &written).await {
                // Everybody in the space is told, and so is this.
                Ok(_) => windows.close(),
                Err(failure) => problem.set(Some(texts.failure(&failure))),
            }
            is_busy.set(false);
        });
    });
    rsx! {
        Pane {
            is_shown,
            buttons: rsx! {
                button {
                    r#type: "button",
                    class: "btn btn-quiet",
                    onclick: move |_| windows.close(),
                    {texts.get("common:actions.cancel")}
                }
                button {
                    r#type: "button",
                    class: "btn btn-primary",
                    disabled: is_busy(),
                    onclick: move |_| submit.call(()),
                    if is_busy() {
                        {texts.get("spaces:category.create.submitting")}
                    } else {
                        {texts.get("spaces:category.create.submit")}
                    }
                }
            },
            if let Some(problem) = problem() {
                Failed { text: problem }
            }
            div {
                SmallTitle { text: texts.get("spaces:category.create.nameLabel") }
                // It comes anew with its form, and so takes the focus each time.
                if is_shown {
                    Field {
                        text: name(),
                        name: texts.get("spaces:category.create.nameLabel"),
                        placeholder: texts.get("spaces:category.create.namePlaceholder"),
                        most: NAME_MOST,
                        is_first: true,
                        onchange: move |text| name.set(text),
                        onenter: submit,
                    }
                }
                p { class: "text-xs text-txt-tertiary mt-1.5", {texts.get("spaces:category.create.hint")} }
            }
        }
    }
}
