use dioxus::prelude::*;
use veyvox_protocol::{Visibility, spaces::CreateSpace as NewSpace};

use super::{
    enter::use_enter,
    visibility::{DESCRIPTION_MOST, Visibilities, Who},
};
use crate::{
    account::use_api,
    host::now_ms,
    texts::use_texts,
    windows::{
        space_parts::{
            Area, COLORS, ColorStrip, Colors, Cut, Field, IconField, Pane, SmallTitle, SpaceCard,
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

/// Makes a space, and opens it. Shows all the while how it is going to look.
#[component]
pub(super) fn Create(is_shown: bool) -> Element {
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
    let example = texts.get("spaces:create.name.placeholder");
    let is_unnamed = name.read().trim().is_empty();
    let shown_name = if is_unnamed { example.clone() } else { name() };
    let who = visibility();
    let is_waiting = is_busy() || chooser.is_busy();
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
                    disabled: is_waiting,
                    onclick: move |_| submit.call(()),
                    if is_busy() {
                        {texts.get("spaces:create.submitting")}
                    } else {
                        {texts.get("spaces:create.submit")}
                    }
                }
            },
            if let Some(problem) = problem() {
                div { role: "alert", class: "note note-danger", {problem} }
            }
            SpaceCard {
                strip: rsx! {
                    ColorStrip { color: Some(color().to_owned()) }
                },
                picture: rsx! {
                    IconField {
                        picture: icon(),
                        name: shown_name.clone(),
                        color: Some(color().to_owned()),
                        label: texts.get("spaces:create.icon.upload"),
                        is_busy: chooser.is_busy(),
                        onpress: move |()| chooser.choose(),
                        onclear: move |()| icon.set(None),
                    }
                },
                name: shown_name,
                is_example: is_unnamed,
                about: Some(description()),
                facts: rsx! {
                    Who { visibility: who }
                },
                div {
                    role: "group",
                    "aria-label": texts.get("spaces:create.icon.colorLabel"),
                    class: "mt-3",
                    Colors {
                        chosen: Some(color().to_owned()),
                        onchoose: move |name| color.set(name),
                    }
                }
            }
            div {
                SmallTitle { text: texts.get("spaces:create.name.label") }
                Field {
                    text: name(),
                    name: texts.get("spaces:create.name.label"),
                    placeholder: example,
                    most: SPACE_NAME_MOST,
                    is_first: true,
                    onchange: move |text| name.set(text),
                    onenter: submit,
                }
            }
            Visibilities { chosen: who, onchoose: move |own| visibility.set(own) }
            div {
                div { class: "flex items-baseline justify-between gap-2",
                    SmallTitle { text: texts.get("spaces:create.description.label") }
                    span { class: "text-[11px] text-txt-tertiary",
                        {
                            texts
                                .fill(
                                    "spaces:create.description.counter",
                                    &[("length", &length(&description.read())), ("max", &DESCRIPTION_MOST)],
                                )
                        }
                    }
                }
                Area {
                    text: description(),
                    name: texts.get("spaces:create.description.label"),
                    placeholder: texts.get("spaces:create.description.placeholder"),
                    rows: 2,
                    most: DESCRIPTION_MOST,
                    onchange: move |text| description.set(text),
                }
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
