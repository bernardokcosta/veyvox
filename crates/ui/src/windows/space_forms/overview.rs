use dioxus::prelude::*;
use veyvox_domain::ids::SpaceId;

use super::NAME_MOST;
use crate::{
    parts::shapes::LOCK,
    texts::use_texts,
    windows::{
        permissions::{Overrides, Privacy},
        space_parts::{DELETE, Failed, Label, NameEditor, Reply},
    },
};

/// What channels and categories have in common on the first page of their settings.
#[component]
pub(super) fn Overview(
    /// Where the texts are: `spaces:channel.settings` or the like.
    texts_in: &'static str,
    /// What it is.
    label: String,
    name: String,
    icon: &'static str,
    normal: Callback<String, String>,
    /// Whether one can change and delete it.
    can_manage: bool,
    /// Whether one can say who sees it.
    can_share: bool,
    space: SpaceId,
    overrides: Overrides,
    problem: Signal<Option<String>>,
    onrename: Callback<(String, Reply)>,
    ondelete: Callback<()>,
    /// What only one of them has.
    #[props(default = rsx! {})]
    children: Element,
) -> Element {
    let texts = use_texts();
    let own = move |key: &str| texts.get(&format!("{texts_in}.{key}"));
    let mut problem = problem;
    let mut is_busy = use_signal(|| false);
    let is_private = overrides.is_private(space);
    let shown = problem().or_else(|| overrides.problem().map(|failure| texts.failure(&failure)));
    let hide = move |is_private: bool| {
        if is_busy() {
            return;
        }
        is_busy.set(true);
        problem.set(None);
        spawn(async move {
            if let Err(failure) = overrides.set_private(space, is_private).await {
                problem.set(Some(texts.failure(&failure)));
            }
            is_busy.set(false);
        });
    };
    rsx! {
        div { class: "space-y-4",
            div {
                Label { text: label }
                NameEditor {
                    name,
                    icon: if is_private { LOCK } else { icon },
                    can_edit: can_manage,
                    action: own("rename"),
                    label: own("nameLabel"),
                    most: NAME_MOST,
                    normal,
                    onsave: onrename,
                }
            }
            {children}
            if let Some(problem) = shown {
                Failed { text: problem }
            }
            if can_share {
                Privacy {
                    label: own("private.label"),
                    description: own("private.description"),
                    note: own("private.note"),
                    is_private,
                    is_busy: is_busy() || overrides.rows().is_none(),
                    onchange: hide,
                }
            }
            if can_manage {
                div { class: "pt-4 border-t border-border-soft",
                    div { class: "block text-xs font-bold text-accent-rose uppercase mb-2",
                        {texts.get("common:labels.dangerZone")}
                    }
                    button {
                        r#type: "button",
                        class: DELETE,
                        onclick: move |_| ondelete.call(()),
                        {own("deleteButton")}
                    }
                }
            }
        }
    }
}
