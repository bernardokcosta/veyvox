use dioxus::prelude::*;
use veyvox_client::api::Answer;
use veyvox_domain::ids::SpaceId;
use veyvox_protocol::{Patch, Visibility, spaces::ChangeSpace};

use super::{requests::Requests, use_change};
use crate::{
    account::use_view,
    parts::{Tone, use_toasts},
    texts::use_texts,
    windows::{
        space_forms::visibility::{DESCRIPTION_MOST, VISIBILITIES, choice, word},
        space_parts::{Area, ChoiceRow, Failed, PageTitle, SavePill, SmallTitle, length},
    },
};

/// Who can enter a space, and what those read who are invited.
#[component]
pub(super) fn Access(space: SpaceId) -> Element {
    let texts = use_texts();
    let toasts = use_toasts();
    let save_it = use_change(space);
    // `None`: as it is saved.
    let mut chosen = use_signal(|| None::<Visibility>);
    let mut written = use_signal(|| None::<String>);
    let mut problem = use_signal(|| None::<String>);
    let mut is_busy = use_signal(|| false);
    let saved = use_view(move |world| {
        let space = &world.space(space)?.space;
        let description = space.description.clone().unwrap_or_default();
        Some((space.visibility, description))
    });
    let Some((visibility, description)) = saved.flatten() else {
        return rsx! {};
    };
    let next = chosen().unwrap_or(visibility);
    let text = written().unwrap_or_else(|| description.clone());
    let is_changed = next != visibility || text != description;
    let mut reset = move || {
        chosen.set(None);
        written.set(None);
        problem.set(None);
    };
    let save = {
        let text = text.trim().to_owned();
        move |()| {
            if is_busy() {
                return;
            }
            is_busy.set(true);
            problem.set(None);
            let change = ChangeSpace {
                visibility: Some(word(next).to_owned()),
                description: Patch::Set(text.clone()),
                ..ChangeSpace::default()
            };
            let done = Callback::new(move |answer: Answer<()>| {
                is_busy.set(false);
                match answer {
                    Ok(()) => {
                        reset();
                        toasts.show(Tone::Success, texts.get("common:states.settingsSaved"));
                    }
                    Err(failure) => problem.set(Some(texts.failure(&failure))),
                }
            });
            save_it.call((change, done));
        }
    };
    let counter = [
        ("length", &length(&text) as &dyn std::fmt::Display),
        ("max", &DESCRIPTION_MOST),
    ];
    rsx! {
        section { class: "space-y-5",
            PageTitle { text: texts.get("spaces:settings.access.title") }
            div {
                SmallTitle { text: texts.get("spaces:settings.access.visibility.label"), gap: "mb-1" }
                p { class: "text-xs text-txt-tertiary mb-2.5", {texts.get("spaces:settings.access.visibility.hint")} }
                div { class: "rounded-lg bg-tint/[0.02] p-4 space-y-1.5",
                    for own in VISIBILITIES {
                        ChoiceRow {
                            label: texts.get(choice(own).label),
                            hint: texts.get(choice(own).hint),
                            is_on: next == own,
                            onchoose: move |()| chosen.set(Some(own)),
                        }
                    }
                }
            }
            div {
                SmallTitle { text: texts.get("spaces:settings.access.description.label"), gap: "mb-1" }
                p { class: "text-xs text-txt-tertiary mb-2.5", {texts.get("spaces:settings.access.description.hint")} }
                div { class: "rounded-lg bg-tint/[0.02] p-4",
                    Area {
                        text,
                        name: texts.get("spaces:settings.access.description.label"),
                        placeholder: texts.get("spaces:settings.access.description.placeholder"),
                        most: DESCRIPTION_MOST,
                        onchange: move |text| written.set(Some(text)),
                    }
                    div { class: "text-[11px] text-txt-tertiary text-right mt-1.5",
                        {texts.fill("spaces:settings.access.description.counter", &counter)}
                    }
                }
            }
            if let Some(problem) = problem() {
                Failed { text: problem }
            }
            if next == Visibility::Request || visibility == Visibility::Request {
                Requests { space }
            }
        }
        if is_changed {
            SavePill {
                is_busy: is_busy(),
                discard: texts.get("common:actions.reset"),
                onsave: save,
                ondiscard: move |()| reset(),
            }
        }
    }
}
