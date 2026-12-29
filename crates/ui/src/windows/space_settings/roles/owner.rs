//! How the owner of a space is shown in it.

use dioxus::prelude::*;
use veyvox_client::api::Answer;
use veyvox_domain::{ids::SpaceId, permissions::Permissions};
use veyvox_protocol::{
    OwnerDisplay, Patch,
    spaces::{ChangeOwnerDisplay, ChangeSpace},
};

use super::super::change::use_change;
use crate::{
    account::use_view,
    app::use_is_light,
    parts::{Drawn, Icon, SwitchRow, Tone, readable, use_toasts},
    talk::OWNER,
    texts::use_texts,
    windows::{
        permissions::{LockNote, permission_name},
        space_parts::{
            BackPill, ColorField, Failed, Field, FieldLabel, PageTitle, SavePill, SmallTitle,
            is_color,
        },
    },
};

/// The colour of the owner where they chose none.
const COLOR: &str = "#fda4af";
const TITLE_MOST: usize = 32;

/// What a space says about its owner.
#[derive(Debug, Clone, PartialEq)]
struct Shown {
    title: String,
    display: OwnerDisplay,
    is_owner: bool,
}

fn use_shown(space: SpaceId) -> Option<Shown> {
    use_view(move |world| {
        let space = &world.space(space)?.space;
        Some(Shown {
            title: space.owner_title.clone().unwrap_or_default(),
            display: space.owner_display.clone(),
            is_owner: space.owner_id == world.me().id,
        })
    })
    .flatten()
}

/// The owner, above the roles: they rank above them all.
#[component]
pub(super) fn OwnerEntry(space: SpaceId, onopen: Callback<()>) -> Element {
    const CROWN: &str =
        "M2.5 7.5l4.8 3.9L12 4l4.7 7.4 4.8-3.9-2 11H4.5l-2-11zM5 20.5h14V22H5v-1.5z";
    const CHEVRON: &str = "M9 5l7 7-7 7";
    let texts = use_texts();
    let is_light = use_is_light();
    let Some(shown) = use_shown(space) else {
        return rsx! {};
    };
    let name = Some(shown.title).filter(|title| !title.is_empty());
    let name = name.unwrap_or_else(|| texts.get("spaces:members.groups.owner"));
    let color = shown.display.color.unwrap_or_else(|| OWNER.to_owned());
    rsx! {
        button {
            r#type: "button",
            class: "w-full flex items-center gap-2.5 px-2 py-2 rounded text-left hover:bg-interactive-hover transition-colors touch:min-h-10",
            onclick: move |_| onopen.call(()),
            Icon { shape: CROWN, size: 16, class: "shrink-0 text-accent-amber" }
            span { class: "min-w-0 flex-1",
                span {
                    class: "block text-sm font-medium truncate",
                    style: "color:{readable(&color, is_light())}",
                    {name}
                }
                span { class: "block text-xs text-txt-tertiary", {texts.get("spaces:roles.owner.entryHint")} }
            }
            Drawn { shape: CHEVRON, size: 16, class: "shrink-0 text-txt-tertiary" }
        }
    }
}

/// How the owner is shown with what was changed about it.
fn shown_with(change: &ChangeOwnerDisplay, saved: &OwnerDisplay) -> OwnerDisplay {
    let overrides = change.color_overrides_roles;
    OwnerDisplay {
        hoisted: change.hoisted.unwrap_or(saved.hoisted),
        color: change.color.clone().apply(saved.color.clone()),
        color_overrides_roles: overrides.unwrap_or(saved.color_overrides_roles),
        crown: change.crown.unwrap_or(saved.crown),
        mentionable: change.mentionable.unwrap_or(saved.mentionable),
    }
}

/// What has to be sent, if anything is different.
fn difference(title: &str, look: &OwnerDisplay, saved: &Shown) -> Option<ChangeSpace> {
    let title = title.trim();
    let was = &saved.display;
    let switched = |now: bool, before: bool| (now != before).then_some(now);
    let display = ChangeOwnerDisplay {
        hoisted: switched(look.hoisted, was.hoisted),
        color: if look.color == was.color {
            Patch::Keep
        } else {
            look.color.clone().into()
        },
        color_overrides_roles: switched(look.color_overrides_roles, was.color_overrides_roles),
        crown: switched(look.crown, was.crown),
        mentionable: switched(look.mentionable, was.mentionable),
    };
    let is_same = display == ChangeOwnerDisplay::default();
    let change = ChangeSpace {
        owner_title: if title == saved.title {
            Patch::Keep
        } else {
            Some(title.to_owned())
                .filter(|title| !title.is_empty())
                .into()
        },
        owner_display: serde_json::to_value(&display).ok().filter(|_| !is_same),
        ..ChangeSpace::default()
    };
    (change != ChangeSpace::default()).then_some(change)
}

/// Changes it, if one is the owner.
#[component]
pub(super) fn EditOwner(space: SpaceId, onback: Callback<()>) -> Element {
    let texts = use_texts();
    let toasts = use_toasts();
    let save_it = use_change(space);
    // `None`: as it is saved.
    let mut title = use_signal(|| None::<String>);
    let mut draft = use_signal(ChangeOwnerDisplay::default);
    let mut problem = use_signal(|| None::<String>);
    let mut is_busy = use_signal(|| false);
    let Some(saved) = use_shown(space) else {
        return rsx! {};
    };
    let is_off = !saved.is_owner;
    let look = shown_with(&draft.read(), &saved.display);
    let written = title().unwrap_or_else(|| saved.title.clone());
    let change = difference(&written, &look, &saved).filter(|_| saved.is_owner);
    let is_unfinished = look.color.as_deref().is_some_and(|color| !is_color(color));
    let mut forget = move || {
        title.set(None);
        draft.set(ChangeOwnerDisplay::default());
        problem.set(None);
    };
    let save = {
        let change = change.clone();
        move |()| {
            let Some(change) = change.clone().filter(|_| !is_busy()) else {
                return;
            };
            is_busy.set(true);
            problem.set(None);
            let done = Callback::new(move |answer: Answer<()>| {
                is_busy.set(false);
                match answer {
                    Ok(()) => {
                        forget();
                        toasts.show(Tone::Success, texts.get("spaces:roles.owner.saved"));
                    }
                    Err(failure) => problem.set(Some(texts.failure(&failure))),
                }
            });
            save_it.call((change, done));
        }
    };
    let permission = texts.get(permission_name(Permissions::MENTION_EVERYONE));
    let card = if is_off {
        "rounded-lg bg-tint/[0.02] p-3.5 space-y-4 min-w-0 opacity-60"
    } else {
        "rounded-lg bg-tint/[0.02] p-3.5 space-y-4 min-w-0"
    };
    rsx! {
        div { class: "space-y-5",
            BackPill { label: texts.get("spaces:roles.backToList"), onpress: onback }
            PageTitle { text: texts.get("spaces:roles.owner.title") }
            if is_off {
                LockNote { {texts.get("spaces:roles.owner.ownerOnly")} }
            }
            p { class: "text-xs text-txt-tertiary", {texts.get("spaces:roles.owner.rolesNote")} }
            div {
                SmallTitle { text: texts.get("spaces:roles.identity") }
                div { class: "{card}",
                    div {
                        FieldLabel { text: texts.get("spaces:members.ownerTitle.label") }
                        Field {
                            text: written,
                            name: texts.get("spaces:members.ownerTitle.label"),
                            placeholder: texts.get("spaces:members.groups.owner"),
                            most: TITLE_MOST,
                            is_off,
                            onchange: move |text| title.set(Some(text)),
                        }
                    }
                    ColorField {
                        label: texts.get("spaces:roles.owner.colorLabel"),
                        value: look.color.clone(),
                        fallback: COLOR,
                        is_off,
                        onchange: move |color| draft.write().color = Patch::Set(color),
                        onreset: move |()| draft.write().color = Patch::Clear,
                    }
                }
            }
            div {
                SmallTitle { text: texts.get("spaces:roles.owner.display") }
                div { class: "{card}",
                    SwitchRow {
                        label: texts.get("spaces:roles.owner.hoisted"),
                        is_on: look.hoisted,
                        is_off_limits: is_off,
                        onchange: move |is_on| draft.write().hoisted = Some(is_on),
                    }
                    SwitchRow {
                        label: texts.get("spaces:roles.owner.colorOverrides"),
                        is_on: look.color_overrides_roles,
                        is_off_limits: is_off,
                        onchange: move |is_on| draft.write().color_overrides_roles = Some(is_on),
                    }
                    SwitchRow {
                        label: texts.get("spaces:roles.owner.crown"),
                        is_on: look.crown,
                        is_off_limits: is_off,
                        onchange: move |is_on| draft.write().crown = Some(is_on),
                    }
                    SwitchRow {
                        label: texts.get("spaces:roles.owner.mentionable"),
                        hint: texts.fill("spaces:roles.mentionableHint", &[("permission", &permission)]),
                        is_on: look.mentionable,
                        is_off_limits: is_off,
                        onchange: move |is_on| draft.write().mentionable = Some(is_on),
                    }
                }
            }
            if let Some(problem) = problem() {
                Failed { text: problem }
            }
        }
        if change.is_some() {
            SavePill {
                is_busy: is_busy(),
                is_off: is_unfinished,
                onsave: save,
                ondiscard: move |()| forget(),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn saved() -> Shown {
        Shown {
            title: "Captain".to_owned(),
            display: OwnerDisplay {
                hoisted: true,
                color: Some("#fda4af".to_owned()),
                color_overrides_roles: false,
                crown: true,
                mentionable: false,
            },
            is_owner: true,
        }
    }

    #[test]
    fn only_what_is_different_is_sent() {
        let saved = saved();
        assert_eq!(difference(" Captain ", &saved.display, &saved), None);

        let draft = ChangeOwnerDisplay {
            color: Patch::Clear,
            crown: Some(false),
            hoisted: Some(true),
            ..ChangeOwnerDisplay::default()
        };
        let sent = difference("", &shown_with(&draft, &saved.display), &saved).unwrap();
        assert_eq!(sent.owner_title, Patch::Clear);
        // Nothing said of a switch leaves it, and nothing said of the color would too.
        let display = sent.owner_display.unwrap();
        assert_eq!(display["crown"], json!(false));
        assert_eq!(display["hoisted"], json!(null));
        assert_eq!(display.get("color"), Some(&json!(null)));
    }
}
