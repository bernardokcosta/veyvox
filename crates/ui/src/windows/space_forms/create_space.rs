use dioxus::prelude::*;
use veyvox_protocol::{Visibility, spaces::CreateSpace as NewSpace};

use super::{
    enter::use_enter,
    visibility::{DESCRIPTION_MOST, VISIBILITIES, choice},
};
use crate::{
    account::use_api,
    host::now_ms,
    layers::Dialog,
    texts::use_texts,
    windows::{
        space_parts::{
            Actions, Area, COLORS, ChoiceRow, Colors, Cut, Failed, Field, Label, SpacePicture,
            length, use_chooser,
        },
        use_windows,
    },
};

/// How long a name can be that is sent. The server says if it is too long for it.
const SPACE_NAME_MOST: usize = 100;

/// Any of the colours, so that not all new spaces look the same.
fn some_color(now_ms: i64) -> &'static str {
    let index = usize::try_from(now_ms).unwrap_or_default() % COLORS.len();
    COLORS[index]
}

/// Makes a space, and opens it.
#[component]
pub(in super::super) fn CreateSpace() -> Element {
    let texts = use_texts();
    let windows = use_windows();
    let api = use_api();
    let enter = use_enter();
    let chooser = use_chooser();
    let mut icon = use_signal(|| None::<String>);
    let mut color = use_signal(|| some_color(now_ms()));
    let mut name = use_signal(String::new);
    let mut visibility = use_signal(Visibility::default);
    let mut description = use_signal(String::new);
    let mut problem = use_signal(|| None::<String>);
    let mut is_busy = use_signal(|| false);
    let submit = use_callback(move |()| {
        let is_waiting = is_busy() || chooser.is_busy();
        let Some(api) = api.peek().clone().filter(|_| !is_waiting) else {
            return;
        };
        let written = name.peek().trim().to_owned();
        if written.is_empty() {
            problem.set(Some(texts.get("spaces:create.name.required")));
            return;
        }
        let about = description.peek().trim().to_owned();
        let space = NewSpace {
            name: written,
            icon: icon.peek().clone(),
            banner: None,
            avatar_color: Some(color().to_owned()),
            visibility: visibility(),
            description: Some(about).filter(|about| !about.is_empty()),
        };
        problem.set(None);
        is_busy.set(true);
        spawn(async move {
            match api.create_space(&space).await {
                Ok(space) => {
                    windows.close();
                    enter.call(space.id);
                }
                Err(failure) => problem.set(Some(texts.failure(&failure))),
            }
            is_busy.set(false);
        });
    });
    let close = move |()| windows.close();
    let shown_name = if name.read().is_empty() {
        "S".to_owned()
    } else {
        name()
    };
    rsx! {
        Dialog { title: texts.get("spaces:create.title"), onclose: close,
            if let Some(problem) = problem() {
                div { class: "mb-3", Failed { text: problem } }
            }
            div { class: "flex justify-center mb-4",
                SpacePicture {
                    picture: icon(),
                    name: shown_name,
                    color: Some(color().to_owned()),
                    size: 80,
                    hint: texts.get("spaces:create.icon.upload"),
                    is_busy: chooser.is_busy(),
                    onpress: move |()| chooser.choose(),
                }
                if icon.read().is_some() {
                    button {
                        r#type: "button",
                        class: "ml-2 self-start mt-1 text-txt-tertiary hover:text-txt-danger text-xs transition-colors",
                        onclick: move |_| icon.set(None),
                        {texts.get("common:actions.remove")}
                    }
                }
            }
            div { class: "mb-4",
                Label { text: texts.get("spaces:create.icon.colorLabel") }
                Colors {
                    chosen: Some(color().to_owned()),
                    class: "justify-center",
                    onchoose: move |name| color.set(name),
                }
            }
            div { class: "mb-4",
                Label { text: texts.get("spaces:create.name.label") }
                Field {
                    text: name(),
                    name: texts.get("spaces:create.name.label"),
                    placeholder: texts.get("spaces:create.name.placeholder"),
                    most: SPACE_NAME_MOST,
                    is_first: true,
                    onchange: move |text| name.set(text),
                    onenter: submit,
                }
            }
            div { class: "mb-4",
                div { class: "text-[11px] text-txt-tertiary font-semibold uppercase tracking-wider mb-2",
                    {texts.get("spaces:create.visibilityLabel")}
                }
                div { class: "space-y-1.5",
                    for own in VISIBILITIES {
                        ChoiceRow {
                            label: texts.get(choice(own).label),
                            hint: texts.get(choice(own).hint),
                            is_on: visibility() == own,
                            is_dense: true,
                            onchoose: move |()| visibility.set(own),
                        }
                    }
                }
            }
            div { class: "mb-4",
                div { class: "text-[11px] text-txt-tertiary font-semibold uppercase tracking-wider mb-1.5",
                    {texts.get("spaces:create.description.label")}
                }
                Area {
                    text: description(),
                    name: texts.get("spaces:create.description.label"),
                    placeholder: texts.get("spaces:create.description.placeholder"),
                    most: DESCRIPTION_MOST,
                    onchange: move |text| description.set(text),
                }
                div { class: "text-[11px] text-txt-tertiary text-right",
                    {
                        texts
                            .fill(
                                "spaces:create.description.counter",
                                &[("length", &length(&description.read())), ("max", &DESCRIPTION_MOST)],
                            )
                    }
                }
            }
            Actions {
                submit: if is_busy() { texts.get("spaces:create.submitting") } else { texts.get("spaces:create.submit") },
                is_off: is_busy() || chooser.is_busy(),
                onsubmit: submit,
                oncancel: close,
            }
        }
        Cut {
            chooser,
            title: texts.get("spaces:create.icon.cropTitle"),
            is_round: true,
            ondone: move |picture: Option<String>| {
                if picture.is_none() {
                    problem.set(Some(texts.get("spaces:create.icon.uploadFailed")));
                }
                icon.set(picture);
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_space_can_have_any_color() {
        let colors: std::collections::BTreeSet<_> = (0..7).map(some_color).collect();
        assert_eq!(colors.len(), COLORS.len());
        assert_eq!(some_color(-1), COLORS[0]);
    }
}
