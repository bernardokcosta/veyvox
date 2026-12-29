use dioxus::prelude::*;
use veyvox_domain::ids::SpaceId;

use crate::{
    account::use_api,
    place::{Place, use_place},
    texts::use_texts,
    windows::{
        space_parts::{Failed, Heir, Heirs, Rich, use_transfer},
        use_windows,
    },
};

/// How far somebody is with handing the space over.
#[derive(Debug, Clone, PartialEq)]
enum Step {
    Begin,
    Choose,
    Sure(Heir),
}

/// What cannot be undone, for the owner alone.
#[component]
pub(super) fn Danger(space: SpaceId) -> Element {
    let texts = use_texts();
    rsx! {
        div {
            div { class: "text-[11px] font-semibold text-txt-danger uppercase tracking-wider mb-2",
                {texts.get("common:labels.dangerZone")}
            }
            div { class: "rounded-lg bg-tint/[0.02] p-4 space-y-4",
                HandOver { space }
                div { class: "border-t border-tint/[0.05]" }
                Delete { space }
            }
        }
    }
}

#[component]
fn HandOver(space: SpaceId) -> Element {
    const AMBER: &str = "bg-accent-amber hover:bg-accent-amber/80 text-white text-sm font-medium rounded transition-colors disabled:opacity-50 touch:min-h-10";
    let texts = use_texts();
    let mut step = use_signal(|| Step::Begin);
    let transfer = use_transfer(space, Callback::new(move |()| step.set(Step::Begin)));
    let shown = match step() {
        Step::Begin => rsx! {
            button {
                r#type: "button",
                class: "px-4 py-2 {AMBER}",
                onclick: move |_| step.set(Step::Choose),
                {texts.get("spaces:settings.overview.transfer.button")}
            }
        },
        Step::Choose => rsx! {
            div { class: "space-y-2",
                Heirs {
                    space,
                    size: 28,
                    class: "max-h-[160px]",
                    onchoose: move |heir| step.set(Step::Sure(heir)),
                }
                button {
                    r#type: "button",
                    class: "text-xs text-txt-tertiary hover:text-txt-secondary transition-colors",
                    onclick: move |_| step.set(Step::Begin),
                    {texts.get("common:actions.cancel")}
                }
            }
        },
        Step::Sure(heir) => rsx! {
            div { class: "space-y-3",
                div { class: "p-2.5 rounded-lg bg-accent-amber/10 border border-accent-amber/20",
                    p { class: "text-sm text-txt-secondary",
                        Rich {
                            pieces: texts.pieces("spaces:settings.overview.transfer.prompt", &[("name", &heir.name)]),
                            strong: "font-semibold text-txt-primary",
                        }
                    }
                }
                div { class: "flex gap-2",
                    button {
                        r#type: "button",
                        class: "px-3 py-1.5 text-sm text-txt-secondary hover:text-txt-primary transition-colors touch:min-h-10",
                        disabled: transfer.is_busy(),
                        onclick: move |_| step.set(Step::Choose),
                        {texts.get("common:actions.back")}
                    }
                    button {
                        r#type: "button",
                        class: "px-3 py-1.5 {AMBER}",
                        disabled: transfer.is_busy(),
                        onclick: move |_| transfer.to(heir.clone()),
                        if transfer.is_busy() {
                            {texts.get("spaces:settings.overview.transfer.transferring")}
                        } else {
                            {texts.get("spaces:settings.overview.transfer.confirm")}
                        }
                    }
                }
            }
        },
    };
    rsx! {
        div {
            p { class: "text-xs text-txt-tertiary mb-3", {texts.get("spaces:settings.overview.transfer.description")} }
            {shown}
        }
    }
}

#[component]
fn Delete(space: SpaceId) -> Element {
    let texts = use_texts();
    let windows = use_windows();
    let api = use_api();
    let mut place = use_place();
    let mut is_sure = use_signal(|| false);
    let mut is_busy = use_signal(|| false);
    let mut problem = use_signal(|| None::<String>);
    let press = move |_| {
        if !is_sure() {
            is_sure.set(true);
            return;
        }
        let Some(api) = api.peek().clone().filter(|_| !is_busy()) else {
            return;
        };
        is_busy.set(true);
        problem.set(None);
        spawn(async move {
            match api.delete_space(space).await {
                Ok(()) => {
                    windows.close();
                    place.set(Place::Home(None));
                }
                Err(failure) => problem.set(Some(texts.failure(&failure))),
            }
            is_busy.set(false);
        });
    };
    rsx! {
        div {
            p { class: "text-xs text-txt-tertiary mb-3", {texts.get("spaces:settings.overview.delete.description")} }
            if let Some(problem) = problem() {
                div { class: "mb-3", Failed { text: problem } }
            }
            button {
                r#type: "button",
                class: "px-4 py-2 bg-accent-rose hover:bg-accent-rose/80 text-white text-sm font-medium rounded transition-colors disabled:opacity-50 touch:min-h-10",
                disabled: is_busy(),
                onclick: press,
                if is_sure() {
                    {texts.get("spaces:settings.overview.delete.confirmAgain")}
                } else {
                    {texts.get("spaces:settings.overview.delete.button")}
                }
            }
        }
    }
}
