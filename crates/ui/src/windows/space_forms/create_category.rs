use dioxus::prelude::*;
use veyvox_domain::ids::SpaceId;

use super::NAME_MOST;
use crate::{
    account::use_api,
    layers::Dialog,
    texts::use_texts,
    windows::{
        space_parts::{Actions, Failed, Field, Label},
        use_windows,
    },
};

/// Makes a category.
#[component]
pub(in super::super) fn CreateCategory(space: SpaceId) -> Element {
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
    let close = move |()| windows.close();
    rsx! {
        Dialog { title: texts.get("spaces:category.create.title"), onclose: close,
            if let Some(problem) = problem() {
                div { class: "mb-3", Failed { text: problem } }
            }
            div { class: "mb-4",
                Label { text: texts.get("spaces:category.create.nameLabel") }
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
            Actions {
                submit: if is_busy() { texts.get("spaces:category.create.submitting") } else { texts.get("spaces:category.create.submit") },
                is_off: is_busy(),
                onsubmit: submit,
                oncancel: close,
            }
        }
    }
}
